import { useEffect, useState } from 'react'
import { ArrowRight, Check, FolderOpen, HardDrive, Import, ShieldCheck, Sparkles, X } from 'lucide-react'
import { api, type LegacyReport, type Setup } from '@/lib/api'
import { Button } from './ui/button'
import { Empty, Notice, Row, Select, type Run } from './shared'

type Step = 'welcome' | 'runtimes' | 'folders' | 'graphics' | 'done'

interface Props {
  setup: Setup
  run: Run
  refresh: () => Promise<void>
  onClose: () => void
}

const STEPS: { id: Step; title: string }[] = [
  { id: 'welcome', title: 'Welcome' },
  { id: 'runtimes', title: 'Runtimes' },
  { id: 'folders', title: 'Folders' },
  { id: 'graphics', title: 'Graphics' },
  { id: 'done', title: 'Ready' },
]

export function OnboardingWizard({ setup, run, refresh, onClose }: Props) {
  const [step, setStep] = useState<Step>('welcome')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [report, setReport] = useState<LegacyReport | null>(null)
  const [roots, setRoots] = useState<string[]>(setup.runtimeRoots.length ? setup.runtimeRoots : [setup.runtimeRoot])
  const [gameDir, setGameDir] = useState(setup.gameDirectory)
  const [newRoot, setNewRoot] = useState('')
  const [rootCheck, setRootCheck] = useState<Record<string, string>>({})
  const [gameCheck, setGameCheck] = useState('')

  useEffect(() => {
    if (!roots.length) setRoots([''])
  }, [roots.length])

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
    setRootCheck(current => ({ ...current, [path]: result.valid ? (result.writable ? 'Ready' : 'Read-only') : result.reason ?? 'Invalid folder' }))
  }

  const validateGame = async () => {
    if (!gameDir.trim()) return
    const result = await api.validateDirectory(gameDir.trim(), 'game')
    if (!result.valid) {
      setGameCheck(result.reason ?? 'Invalid folder')
    } else if (result.detail?.note) {
      setGameCheck(result.detail.note)
    } else {
      setGameCheck('Game directory looks valid.')
    }
  }

  const saveFolders = () => guard(async () => {
    const cleanRoots = roots.map(r => r.trim()).filter(Boolean)
    await api.saveHostSettings(cleanRoots, gameDir.trim() || null, setup.execution)
    await refresh()
    next()
  })

  const finish = () => guard(async () => {
    await api.completeSetup()
    await refresh()
    onClose()
  })

  const selected = setup.runtimes.find(runtime => runtime.id === setup.prefs.selected)
  const recommended = selected?.presets.Recommended
  const gpu = setup.gpuName ?? 'an unknown GPU'
  const missingRequired = setup.health.filter(cap => !cap.available && selected?.requires.includes(cap.id))

  return (
    <dialog className="confirm-dialog wizard-dialog" open aria-label="First-launch setup">
      <div className="section-title">
        <h2>VI Launcher setup</h2>
        <Button variant="ghost" size="icon" aria-label="Skip setup" onClick={finish}><X /></Button>
      </div>
      <ol className="wizard-steps" aria-label="Setup progress">
        {STEPS.map((item, i) => <li key={item.id} aria-current={i === index ? 'step' : undefined}
          className={i < index ? 'done' : i === index ? 'current' : ''}>{i < index ? <Check size={13} /> : i + 1} {item.title}</li>)}
      </ol>

      {error && <Notice error>{error}</Notice>}

      {step === 'welcome' && <div className="wizard-body">
        <p>VI Launcher manages game-compatibility runtimes. It does not install or redistribute the games themselves. Setup takes about a minute and can be skipped.</p>
        {setup.legacyData && !report && <section className="panel padded">
          <div className="section-title"><h3><Import size={16} /> Existing setup found</h3></div>
          <p className="panel-note">We found data from a previous installation at <code>{setup.legacyData}</code>. Import settings, saves, backups and history without changing the original.</p>
          <div className="actions">
            <Button disabled={busy} onClick={importLegacy}><Import /> Import existing setup</Button>
            <Button variant="outline" disabled={busy} onClick={next}>Start fresh</Button>
          </div>
        </section>}
        {report && <Notice>Imported {report.backups} backups, {report.traces} session traces and {report.logs} logs. The original folder was not modified.</Notice>}
        {!setup.legacyData && (setup.runtimes.length > 0
          ? <section className="panel padded">
              <div className="section-title"><h3><Check size={16} /> Existing setup detected</h3></div>
              <p className="panel-note">Your current runtimes, settings and saves are already in place. You can review folders and graphics, or skip this and go straight to Play.</p>
            </section>
          : <Empty title="No runtimes yet">You can add an existing installation on the next step, or install a runtime from its own upstream project. VI Launcher does not download or bundle runtimes.</Empty>)}
        <div className="actions wizard-footer">
          <Button variant="ghost" onClick={finish}>Skip for now</Button>
          <Button onClick={next}>{report ? 'Continue' : 'Next'} <ArrowRight size={15} /></Button>
        </div>
      </div>}

      {step === 'runtimes' && <div className="wizard-body">
        <p>These runtimes were found in your runtime folders. You can also import a runtime folder and descriptor later from the Runtimes page.</p>
        {setup.runtimes.length === 0
          ? <Empty title="No runtimes detected">Add an existing installation on the next step, or install a runtime from its own upstream project. VI Launcher does not download or bundle runtimes.</Empty>
          : <ul className="wizard-list">
              {setup.runtimes.map(runtime => <li key={runtime.id}>
                <strong>{runtime.name}</strong>
                <span>{runtime.version} · {runtime.origin} · {runtime.trust}{runtime.launchIssue ? ' · needs attention' : ' · ready'}</span>
              </li>)}
            </ul>}
        {missingRequired.length > 0 && <Notice error>Missing for the selected runtime: {missingRequired.map(cap => cap.label).join(', ')}. You can continue, but Play will explain what to install.</Notice>}
        <div className="actions wizard-footer">
          <Button variant="outline" onClick={back}>Back</Button>
          <Button onClick={next}>Next <ArrowRight size={15} /></Button>
        </div>
      </div>}

      {step === 'folders' && <div className="wizard-body">
        <Row title="Runtime folders" description="Folders that contain runtime installations. Add more than one if you keep builds in different places.">
          <div className="wizard-paths">
            {roots.map((root, i) => <div key={i} className="wizard-path-row">
              <input className="text-input" aria-label={`Runtime folder ${i + 1}`} value={root}
                onChange={e => setRoots(current => current.map((value, j) => j === i ? e.target.value : value))} />
              <Button size="sm" variant="outline" onClick={() => validateRoot(root)}><FolderOpen size={14} /> Check</Button>
              {roots.length > 1 && <Button size="sm" variant="ghost" aria-label="Remove folder"
                onClick={() => setRoots(current => current.filter((_, j) => j !== i))}><X size={14} /></Button>}
            </div>)}
            <div className="wizard-path-row">
              <input className="text-input" aria-label="Add another runtime folder" placeholder="/path/to/runtimes" value={newRoot} onChange={e => setNewRoot(e.target.value)} />
              <Button size="sm" variant="outline" onClick={() => { if (newRoot.trim()) { setRoots(current => [...current, newRoot.trim()]); setNewRoot('') } }}>Add</Button>
            </div>
            {Object.entries(rootCheck).map(([path, message]) => <p key={path} className="panel-note" title={path}>{message}</p>)}
          </div>
        </Row>
        <Row title="Game directory" description="Where game files such as GTA6-Build live. Leave this the same as a runtime folder unless a runtime documents a separate layout.">
          <div className="wizard-paths">
            <div className="wizard-path-row">
              <input className="text-input" aria-label="Game directory" value={gameDir} onChange={e => setGameDir(e.target.value)} />
              <Button size="sm" variant="outline" onClick={validateGame}><HardDrive size={14} /> Validate</Button>
            </div>
            {gameCheck && <p className="panel-note">{gameCheck}</p>}
          </div>
        </Row>
        <div className="actions wizard-footer">
          <Button variant="outline" onClick={back}>Back</Button>
          <Button disabled={busy} onClick={saveFolders}>Save folders <ArrowRight size={15} /></Button>
        </div>
      </div>}

      {step === 'graphics' && <div className="wizard-body">
        <section className="panel padded">
          <div className="section-title"><h3><Sparkles size={16} /> Recommended setup</h3></div>
          {selected && recommended ? <>
            <p><strong>{selected.name}</strong> recommends the <strong>{recommended}</strong> preset for {gpu}.</p>
            <p className="panel-note">The recommendation uses the modes this runtime provides and the memory and GPU detected on this machine. It is a starting point, not a compatibility guarantee. You can change it any time on the Graphics page.</p>
          </> : <p className="panel-note">No runtime is selected yet. You can choose graphics settings after adding one.</p>}
        </section>
        <div className="actions wizard-footer">
          <Button variant="outline" onClick={back}>Back</Button>
          <Button onClick={next}>Next <ArrowRight size={15} /></Button>
        </div>
      </div>}

      {step === 'done' && <div className="wizard-body">
        <Empty title="You're ready">
          {selected ? <>Press <strong>Play</strong> on the Play page. Your settings and saves are kept, and you can change folders or execution options in Settings.</>
            : <>Add a runtime from the Runtimes page when you have one installed. Everything else is ready.</>}
        </Empty>
        <p className="panel-note"><ShieldCheck size={14} /> Sandboxing, memory watchdogs and diagnostics stay optional and are off unless a runtime requires them or you enable them.</p>
        <div className="actions wizard-footer">
          <Button variant="outline" onClick={back}>Back</Button>
          <Button disabled={busy} onClick={finish}><Check /> Finish</Button>
        </div>
      </div>}
    </dialog>
  )
}
