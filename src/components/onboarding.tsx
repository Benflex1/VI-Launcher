import { useCallback, useEffect, useRef, useState } from 'react'
import { ChevronRight, Import, LoaderCircle, Play } from 'lucide-react'
import { api, type FirstRun, type LauncherUpdate, type LegacyReport, type Setup } from '@/lib/api'
import { Button } from './ui/button'
import { Header, Notice, PathField } from './shared'
import { InstallRuntimes } from './runtime-install'

interface Props {
  setup: Setup
  refresh: () => Promise<void>
  update: LauncherUpdate | null
  onUpdate: (update: LauncherUpdate) => void
  onClose: () => void
}

/**
 * First run on one screen. The launcher looks for the game and names one
 * runtime for this computer; what is left for the user is whether they trust
 * it. When nothing is left to decide after something the user did here, the
 * screen goes to Play. If everything was there from the start, it waits for
 * them, so that nobody misses it. It is not a modal: it replaces the page area
 * until setup is finished or skipped.
 */
export function OnboardingView({ setup, refresh, update, onUpdate, onClose }: Props) {
  const [busy, setBusy] = useState(false)
  const [installing, setInstalling] = useState(false)
  const [error, setError] = useState('')
  /** Copies of the game on this computer; null while they are looked for. */
  const [copies, setCopies] = useState<string[] | null>(null)
  const [folder, setFolder] = useState('')
  const [choosing, setChoosing] = useState(false)
  const [result, setResult] = useState<FirstRun | null>(null)
  const [report, setReport] = useState<LegacyReport | null>(null)
  const [runtimeFolder, setRuntimeFolder] = useState('')
  const [decided, setDecided] = useState(false)
  const chosen = useRef(false)
  const closing = useRef(false)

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
    setReport(await api.importLegacy(setup.legacyData))
    await refresh()
  })

  const useGame = (path: string) => guard(async () => {
    setResult(await api.firstRun(path))
    setChoosing(false)
    await refresh()
  })
  const choose = (path: string) => {
    if (!path.trim()) return
    chosen.current = true
    setDecided(true)
    void useGame(path.trim())
  }

  // The folder is only remembered, so one copy needs no question.
  const start = useRef(useGame)
  start.current = useGame
  useEffect(() => {
    let current = true
    api.findGame().catch(() => []).then(async found => {
      if (!current) return
      if (found.length === 1 && !chosen.current) await start.current(found[0])
      if (current) setCopies(found)
    })
    return () => { current = false }
  }, [])

  const importRuntime = (path: string) => guard(async () => {
    await api.importRuntime(path.trim())
    setRuntimeFolder('')
    setDecided(true)
    await refresh()
  })

  const finish = useCallback(async () => {
    setBusy(true)
    setError('')
    try {
      await api.completeSetup()
      await refresh()
      onClose()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }, [refresh, onClose])

  const selected = setup.runtimes.find(runtime => runtime.id === setup.prefs.selected)
  const recommendation = setup.recommendation
  const looking = copies === null && !result
  const several = !result && (copies?.length ?? 0) > 1
  const ready = Boolean(selected && result?.gameFilesFound) && !(setup.legacyData && !report)

  useEffect(() => {
    if (!decided || !ready || busy || installing || closing.current) return
    closing.current = true
    void finish()
  }, [decided, ready, busy, installing, finish])

  return (
    <div className="content onboarding-content" key="onboarding">
      <Header title="Welcome to VI Launcher" description="VI Launcher finds your game and sets everything else up."
        actions={<Button variant="outline" size="sm" disabled={busy || installing} onClick={() => void finish()}>Skip setup</Button>} />

      {error && <Notice error>{error}</Notice>}
      {setup.unsupportedHost && <Notice error>{setup.unsupportedHost}</Notice>}

      {setup.legacyData && !report && <section className="panel padded">
        <div className="section-title"><h3><Import size={16} /> Existing setup found</h3></div>
        <p className="panel-note flow">Data from a previous installation was found at <code>{setup.legacyData}</code>. Import its settings, saves, backups and history without changing the original.</p>
        <div className="actions">
          <Button disabled={busy} onClick={importLegacy}><Import /> Import existing setup</Button>
        </div>
      </section>}
      {report && <Notice>Imported {report.backups} backups, {report.traces} session traces and {report.logs} logs. The original folder was not modified.</Notice>}

      <section className="panel padded wizard-body" aria-label="Your game">
        {looking && <p className="wizard-looking" role="status"><LoaderCircle size={15} className="animate-spin" aria-hidden /> Looking for your game on this computer…</p>}
        {result && <ul className="wizard-list" aria-label="Setup result">
          <li><strong>Game</strong><span>{result.gameFilesFound ? result.gameDirectory
            : `The game was not found in ${result.gameDirectory}. Choose the folder that contains game_scarlett_master.exe.`}</span>
            {result.gameFilesFound && !choosing && <Button size="sm" variant="ghost" disabled={busy || installing} onClick={() => setChoosing(true)}>Choose another folder</Button>}</li>
          {selected && <li><strong>Runtime</strong><span>{selected.name}{result.imported ? ` · found in ${selected.root}` : ''}</span></li>}
          {selected && recommendation.preset && <li><strong>Graphics</strong>
            <span>{recommendation.preset} · {recommendation.reason}</span></li>}
        </ul>}

        {several && <div>
          <strong>Which copy of the game do you want to play?</strong>
          <ul className="wizard-list" aria-label="Copies of the game">
            {copies?.map(path => <li key={path}><span>{path}</span>
              <Button size="sm" variant="outline" disabled={busy} aria-label={`Use ${path}`} onClick={() => choose(path)}>Use this one</Button></li>)}
          </ul>
        </div>}

        {(looking || several || choosing || !result?.gameFilesFound) && <form className="wizard-choose" onSubmit={event => { event.preventDefault(); choose(folder) }}>
          <div><strong>{looking || several || choosing ? 'Or choose the folder yourself' : 'Where is your game?'}</strong>
            <p>The folder with your game files. Nothing in it is run or changed.</p></div>
          <div className="wizard-path-row">
            <PathField ariaLabel="Game folder" placeholder="/path/to/game" value={folder} onChange={setFolder} onPick={choose}
              disabled={busy || installing} title="Choose the folder with your game files" />
            <Button type="submit" variant="outline" disabled={busy || installing || !folder.trim()}>Use folder</Button>
          </div>
        </form>}
      </section>

      {(installing || (!selected && !looking)) && !setup.mock && <>
        <InstallRuntimes suggest disabled={busy} onBusy={setInstalling} onInstalled={async outcome => {
          setDecided(true)
          await api.select(outcome.id)
          await refresh()
        }} />
        {!installing && <details className="panel advanced">
          <summary>I already have a runtime <ChevronRight size={14} aria-hidden /></summary>
          <form className="wizard-choose" onSubmit={event => { event.preventDefault(); void importRuntime(runtimeFolder) }}>
            <p>Choose its folder. VI Launcher looks for a supported runtime in it and in the folders above.</p>
            <div className="wizard-path-row">
              <PathField ariaLabel="Runtime folder" placeholder="/path/to/runtime" value={runtimeFolder}
                onChange={setRuntimeFolder} onPick={path => void importRuntime(path)} disabled={busy} title="Choose the folder of a runtime" />
              <Button type="submit" variant="outline" disabled={busy || !runtimeFolder.trim()}>Add runtime</Button>
            </div>
          </form>
        </details>}
      </>}

      <div className="wizard-end">
        {update && <label className="check">
          <input type="checkbox" checked={update.autoCheck} onChange={event => {
            const autoCheck = event.target.checked
            void api.launcherUpdateSettings(autoCheck, update.autoInstall, update.channel).then(onUpdate).catch(e => setError(String(e)))
          }} />
          <span>Tell me about new versions of VI Launcher
            <small>It asks GitHub once a day while it is open and sends nothing about you.</small></span>
        </label>}
        {selected && !installing && <Button disabled={busy} onClick={() => void finish()}><Play fill="currentColor" /> Continue to Play</Button>}
      </div>
    </div>
  )
}
