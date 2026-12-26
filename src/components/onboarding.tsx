import { useCallback, useEffect, useRef, useState } from 'react'
import { Import, LoaderCircle, Play } from 'lucide-react'
import { api, type FirstRun, type LauncherUpdate, type LegacyReport, type Setup } from '@/lib/api'
import { Button } from './ui/button'
import { FirstRuntime, type RuntimeInstalls } from './runtime-install'
import { More, Notice, PathField, Section } from './shared'
import { rich, said, t } from '@/lib/language'

interface Props {
  setup: Setup
  installs: RuntimeInstalls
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
export function OnboardingView({ setup, installs, refresh, update, onUpdate, onClose }: Props) {
  const [busy, setBusy] = useState(false)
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
  const installing = installs.installing !== null
  useEffect(() => { if (installing) setDecided(true) }, [installing])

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

  return <div className="stage welcome">
    <div className="stage-main">
      <h1 className="headline">{t('Welcome to Pierhead')}</h1>
      <div className="steps">
        {error && <Notice error>{error}</Notice>}
        {setup.unsupportedHost && <Notice error>{setup.unsupportedHost}</Notice>}

        {setup.legacyData && !report && <Section title={t('Existing setup found')}>
          <p className="text">{rich('Data from a previous installation was found at {path}. Import its settings, saves, backups and history without changing the original.', { path: <code>{setup.legacyData}</code> })}</p>
          <div className="actions"><Button disabled={busy} onClick={importLegacy}><Import /> {t('Import existing setup')}</Button></div>
        </Section>}
        {report && <Notice>{t('Imported {backups} backups, {traces} session traces and {logs} logs. The original folder was not modified.', { backups: report.backups, traces: report.traces, logs: report.logs })}</Notice>}

        <Section title={t('Your game')}>
          {looking && <p className="state" role="status"><LoaderCircle className="spin" aria-hidden /> {t('Looking for your game on this computer…')}</p>}
          {result && <dl className="facts" aria-label={t('Setup result')}>
            <dt>{t('Folder')}</dt><dd>{result.gameFilesFound ? result.gameDirectory
              : t('The game was not found in {folder}. Choose the folder that contains game_scarlett_master.exe.', { folder: result.gameDirectory })}
              {result.gameFilesFound && !choosing && <Button size="sm" variant="quiet" disabled={busy || installing} onClick={() => setChoosing(true)}>{t('Choose another folder')}</Button>}</dd>
            {selected && <><dt>{t('Runtime')}</dt><dd>{result.imported ? t('{runtime}, found in {folder}', { runtime: selected.name, folder: selected.root }) : selected.name}</dd></>}
            {selected && recommendation.preset && <><dt>{t('Graphics')}</dt><dd>{said(recommendation.preset)}. {said(recommendation.reason)}</dd></>}
          </dl>}

          {several && <>
            <p>{t('Which copy of the game do you want to play?')}</p>
            <ul className="files" aria-label={t('Copies of the game')}>
              {copies?.map(path => <li key={path}><span>{path}</span>
                <Button size="sm" variant="secondary" disabled={busy} aria-label={t('Use {name}', { name: path })} onClick={() => choose(path)}>{t('Use this one')}</Button></li>)}
            </ul>
          </>}

          {(looking || several || choosing || !result?.gameFilesFound) && <>
            <p className="text">{looking || several || choosing ? t('Or choose the folder yourself.') : result ? t('Choose the folder with your game files.') : t('Your game was not found on this computer. Choose the folder with your game files.')} {t('Nothing in it is run or changed.')}</p>
            <form onSubmit={event => { event.preventDefault(); choose(folder) }}>
              <PathField ariaLabel={t('Game folder')} placeholder="/path/to/game" value={folder} onChange={setFolder} onPick={choose}
                disabled={busy || installing} title={t('Choose the folder with your game files')} />
              <Button type="submit" variant="secondary" disabled={busy || installing || !folder.trim()}>{t('Use folder')}</Button>
            </form>
          </>}
        </Section>

        {(installing || (!selected && !looking)) && !setup.mock && <>
          <FirstRuntime installs={installs} disabled={busy} />
          {!installing && <More summary={t('I already have a runtime')}>
            <p className="text">{t('Choose its folder. Pierhead looks for a supported runtime in it and in the folders above.')}</p>
            <form onSubmit={event => { event.preventDefault(); void importRuntime(runtimeFolder) }}>
              <PathField ariaLabel={t('Runtime folder')} placeholder="/path/to/runtime" value={runtimeFolder}
                onChange={setRuntimeFolder} onPick={path => void importRuntime(path)} disabled={busy} title={t('Choose the folder of a runtime')} />
              <Button type="submit" variant="secondary" disabled={busy || !runtimeFolder.trim()}>{t('Add runtime')}</Button>
            </form>
          </More>}
        </>}

        <div className="steps-end">
          {update && <label className="check">
            <input type="checkbox" checked={update.autoCheck && update.everything} onChange={event => {
              const agreed = event.target.checked
              void api.launcherUpdateSettings(agreed, agreed, update.autoInstall, update.channel).then(onUpdate).catch(e => setError(String(e)))
            }} />
            <span>{t('Tell me about new versions of Pierhead, runtimes and mods')}<small>{t('It asks their projects once a day while it is open and sends nothing about you.')}</small></span>
          </label>}
          <div className="actions">
            {selected && !installing && <Button disabled={busy} onClick={() => void finish()}><Play fill="currentColor" /> {t('Continue to Play')}</Button>}
            <Button variant="quiet" disabled={busy || installing} onClick={() => void finish()}>{t('Skip setup')}</Button>
          </div>
        </div>
      </div>
    </div>
  </div>
}
