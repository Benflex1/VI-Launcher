import { useState } from 'react'
import { Check, Import, Play, Search } from 'lucide-react'
import { api, type FirstRun, type LegacyReport, type Setup } from '@/lib/api'
import { Button } from './ui/button'
import { Header, Notice, PathField, Row, type Run } from './shared'
import { InstallRuntimes } from './runtime-install'

interface Props {
  setup: Setup
  run: Run
  refresh: () => Promise<void>
  onClose: () => void
}

/** First run on one screen: the user points at their game and VI Launcher
 * finds the runtime, selects it and applies the recommended graphics. It is
 * not a modal: it replaces the page area until setup is finished or skipped. */
export function OnboardingView({ setup, refresh, onClose }: Props) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [folder, setFolder] = useState('')
  const [result, setResult] = useState<FirstRun | null>(null)
  const [report, setReport] = useState<LegacyReport | null>(null)
  const [runtimeFolder, setRuntimeFolder] = useState('')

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

  const findGame = () => guard(async () => {
    setResult(await api.firstRun(folder.trim()))
    await refresh()
  })

  const importRuntime = () => guard(async () => {
    await api.importRuntime(runtimeFolder.trim())
    setRuntimeFolder('')
    await refresh()
  })

  const finish = () => guard(async () => {
    await api.completeSetup()
    await refresh()
    onClose()
  })

  const selected = setup.runtimes.find(runtime => runtime.id === setup.prefs.selected)
  const recommendation = setup.recommendation

  return (
    <div className="content onboarding-content" key="onboarding">
      <Header title="Welcome to VI Launcher" description="Show VI Launcher where your game is. It finds a supported runtime and sets everything else up."
        actions={<Button variant="ghost" size="sm" disabled={busy} onClick={finish}>Skip setup</Button>} />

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

      <section className="panel padded wizard-body">
        <Row title="Where is your game?" description="Choose the folder with your game files. VI Launcher looks for a supported runtime in and around it. Nothing there is run or changed.">
          <div className="wizard-path-row">
            <PathField ariaLabel="Game folder" placeholder="/path/to/game" value={folder} onChange={setFolder}
              disabled={busy} title="Select game folder" />
            <Button disabled={busy || !folder.trim()} onClick={findGame}><Search size={15} /> Find</Button>
          </div>
        </Row>

        {(result || selected) && <ul className="wizard-list" aria-label="Setup result">
          {result && <li><strong>Game</strong><span>{result.gameFilesFound
            ? result.gameDirectory
            : `${result.gameDirectory} · the game files a runtime expects were not found here; Play checks again before launching`}</span></li>}
          <li><strong>Runtime</strong><span>{selected
            ? `${selected.name}${result?.imported ? ` · found in ${selected.root}` : ''}`
            : 'Not found'}</span></li>
          {selected && recommendation.preset && <li><strong>Graphics</strong>
            <span>{recommendation.preset} · {recommendation.reason}</span></li>}
        </ul>}

        {!selected && (result || setup.runtimes.length === 0) &&
          <Row title="Runtime not found?" description="Choose the folder of a runtime you already have, or install one below.">
            <div className="wizard-path-row">
              <PathField ariaLabel="Runtime folder" placeholder="/path/to/runtime" value={runtimeFolder}
                onChange={setRuntimeFolder} disabled={busy} title="Select runtime folder" />
              <Button variant="outline" disabled={busy || !runtimeFolder.trim()} onClick={importRuntime}>Add runtime</Button>
            </div>
          </Row>}

        {!selected && !setup.mock && (result || setup.runtimes.length === 0) &&
          <InstallRuntimes disabled={busy} onInstalled={async outcome => {
            await api.select(outcome.id)
            await refresh()
          }} />}

        <div className="actions wizard-footer">
          <Button disabled={busy || !selected} onClick={finish}>
            {selected ? <><Play fill="currentColor" /> Continue to Play</> : <><Check /> Continue</>}
          </Button>
        </div>
      </section>
    </div>
  )
}
