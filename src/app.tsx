import { Activity, ArrowUpCircle, Boxes, ChevronLeft, Gamepad2, HardDrive, Puzzle, Settings2, ShieldCheck, SlidersHorizontal, X, PanelTopClose, Minus, Square } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { pickPath } from '@/lib/picker'
import { api, type Kind, type LatestSaves, type LauncherUpdate, type SessionKind, type Settings, type Setup, type PlayState, type Status } from '@/lib/api'
import { Button } from '@/components/ui/button'
import { PlayPage, useLatestSaves, usePreflight } from '@/components/play'
import { GraphicsPage } from '@/components/graphics'
import { SavesPage, UpdatesPage } from '@/components/library'
import { useLauncherInstaller } from '@/components/launcher-updates'
import { RuntimesPage } from '@/components/runtimes'
import { DiagnosticsPage } from '@/components/diagnostics'
import { SettingsPage, type SettingsTarget } from '@/components/settings'
import { ModsPage } from '@/components/mods'
import { OnboardingView } from '@/components/onboarding'
import { duration, Empty, fixFor, Header, Notice } from '@/components/shared'

const pages = [
  { title: 'Play', icon: Gamepad2 },
  { title: 'Graphics', icon: SlidersHorizontal },
  { title: 'Runtimes', icon: Boxes },
  { title: 'Mods', icon: Puzzle },
  { title: 'Saves', icon: HardDrive },
  { title: 'Diagnostics', icon: Activity },
  { title: 'Settings', icon: Settings2 },
] as const
/** Updates opens from Settings (and the topbar chip). */
type Page = typeof pages[number]['title'] | SettingsTarget
const section = (page: Page) => (page === 'Updates' ? 'Settings' : page)
const isControl = (target: EventTarget) => target instanceof Element && Boolean(target.closest('button, a, input, select, summary'))
const windowAction = (action: Parameters<typeof api.window>[0]) => void api.window(action).catch(() => undefined)

/** What the page shows from the click until the back end reports the same. */
const begun = (task: 'start' | 'setUp'): PlayState => ({ state: 'preparing', task, phase: 'Getting ready', received: 0, total: 0 })
const under = (play: PlayState | null) => play !== null && ['preparing', 'running', 'stopping'].includes(play.state)
const initialStatus: Status = { play: null, gamePid: null, active: null, history: [], logs: [], external: null, notice: null }

/** What the graphics settings of a runtime were before a change. */
type Step = { runtime: string; settings: Settings }

export function App() {
  const [page, setPage] = useState<Page>('Play')
  const [setup, setSetup] = useState<Setup | null>(null)
  const [status, setStatus] = useState(initialStatus)
  const [draft, setDraft] = useState<Settings>()
  const [steps, setSteps] = useState<Step[]>([])
  /** The change of the graphics settings that is being saved. False: it was refused. */
  const saving = useRef<Promise<boolean>>(undefined)
  const [pending, setPending] = useState(false)
  const [message, setMessage] = useState<{ text: string; error: boolean }>()
  const [loadError, setLoadError] = useState('')
  const [launcherUpdate, setLauncherUpdate] = useState<LauncherUpdate | null>(null)
  const installer = useLauncherInstaller(setLauncherUpdate)
  const { installQuietly } = installer
  const [starting, setStarting] = useState(false)
  /** The runtime being set up from Play. */
  const [settingUp, setSettingUp] = useState<string | null>(null)
  const [ending, setEnding] = useState(false)
  /** Saves to look at before they are added, on the Saves page. */
  const [comparing, setComparing] = useState<LatestSaves | null>(null)
  const cancelled = useRef(false)
  const busy = useRef(false)
  const shown = useRef<Page>(page)
  shown.current = page
  const scroll = useRef<HTMLElement>(null)
  const wasPreparing = useRef(false)
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    const check = () => setMaximized(window.innerWidth >= screen.availWidth && window.innerHeight >= screen.availHeight)
    check()
    window.addEventListener('resize', check)
    return () => window.removeEventListener('resize', check)
  }, [])
  // Answers can overtake each other; only the one to the last question counts.
  const asked = useRef(0)
  const includeLogs = page === 'Diagnostics'
  const readStatus = useCallback(async () => {
    const turn = ++asked.current
    const next = await api.status(includeLogs)
    if (turn === asked.current) setStatus(current => ({ ...current, ...next }))
    return next.play
  }, [includeLogs])
  const latestStatus = useRef(readStatus)
  latestStatus.current = readStatus
  // Everything that changes what Play shows ends with this, so the state is
  // read again too.
  const refreshSetup = useCallback(async () => {
    const data = await api.setup()
    if (data.version !== 1) throw new Error('Unsupported runtime adapter contract.')
    await latestStatus.current().catch(() => undefined)
    setSetup(data)
  }, [])
  useEffect(() => { void refreshSetup().catch(error => setLoadError(String(error))) }, [refreshSetup])
  // Update notification state is read locally. The network is contacted only
  // when the user opted in to automatic checks (the backend enforces the
  // daily limit); failures never interrupt the launcher.
  useEffect(() => {
    let canceled = false
    api.launcherUpdate().then(async view => {
      if (canceled) return
      setLauncherUpdate(view)
      if (!view.autoCheck) return
      const checked = await api.checkLauncherUpdate(true)
      if (canceled) return
      setLauncherUpdate(checked)
      if (checked.available && !checked.hidden && checked.autoInstall && checked.install.kind === 'appImage') await installQuietly()
    }).catch(() => undefined)
    return () => { canceled = true }
  }, [installQuietly])
  useEffect(() => {
    let canceled = false
    let timer: ReturnType<typeof setTimeout>
    let inFlight = false
    const poll = async () => {
      if (inFlight) return
      inFlight = true
      let delay = 4000
      try {
        if (document.visibilityState === 'visible') {
          const play = await readStatus()
          delay = play?.state === 'running' ? 750 : under(play) || starting || settingUp !== null ? 400 : 2500
        }
      } catch {
        // Keep the last confirmed state while the desktop bridge is busy.
      } finally {
        inFlight = false
        if (!canceled) timer = setTimeout(poll, delay)
      }
    }
    const resume = () => {
      clearTimeout(timer)
      if (document.visibilityState === 'visible') void poll()
    }
    void poll()
    document.addEventListener('visibilitychange', resume)
    return () => { canceled = true; clearTimeout(timer); document.removeEventListener('visibilitychange', resume) }
    // The click starts a new round, so what follows it shows at once.
  }, [readStatus, starting, settingUp])
  useEffect(() => {
    const preparing = status.active?.kind === 'PrepareShaders'
    if (wasPreparing.current && !preparing && status.history[0]?.outcome === 'Completed') {
      void refreshSetup().catch(error => setMessage({ text: String(error), error: true }))
    }
    wasPreparing.current = preparing
  }, [status.active?.kind, status.history, refreshSetup])
  useEffect(() => { scroll.current?.scrollTo(0, 0) }, [page])
  useEffect(() => {
    const navigate = (event: KeyboardEvent) => {
      if (!event.altKey || event.ctrlKey || event.shiftKey || event.metaKey || document.querySelector('dialog[open]')) return
      const next = pages[Number(event.key) - 1]
      if (!next) return
      event.preventDefault()
      setPage(next.title)
    }
    window.addEventListener('keydown', navigate)
    return () => window.removeEventListener('keydown', navigate)
  }, [])
  useEffect(() => {
    if (!status.notice) return
    setMessage({ text: status.notice, error: true })
  }, [status.notice])
  useEffect(() => {
    if (!message || message.error) return
    const handle = window.setTimeout(() => setMessage(undefined), 4200)
    return () => window.clearTimeout(handle)
  }, [message])
  const runtime = setup?.runtimes.find(build => build.id === setup.prefs.selected)
  const settings = runtime ? setup?.prefs.settings[runtime.id] : undefined
  useEffect(() => { setDraft(settings) }, [settings])
  const preflight = usePreflight(runtime?.id, page === 'Play' && !status.active)
  const { saves, askAgain } = useLatestSaves(runtime, page === 'Play' && !status.active)
  const waiting = starting ? 'start' : settingUp !== null && settingUp === runtime?.id ? 'setUp' : null
  const play = waiting && !under(status.play) ? begun(waiting) : status.play
  // A runtime whose files changed while the launcher was open: the question
  // needs their new digest.
  const unasked = play?.state === 'blocked' && play.fix === 'accept' && Boolean(runtime) && !runtime?.needsAcceptance && !runtime?.wrapperChanged
  useEffect(() => { if (unasked) void refreshSetup().catch(() => undefined) }, [unasked, refreshSetup])

  const run = async (action: () => Promise<void>, label?: string) => {
    if (busy.current) return
    busy.current = true
    setPending(true)
    setMessage(undefined)
    try {
      await action()
      if (label) setMessage({ text: label, error: false })
    } catch (error) {
      setMessage({ text: String(error), error: true })
    } finally {
      busy.current = false
      setPending(false)
    }
  }
  const chooseRuntime = (id: string) => void run(async () => {
    await api.select(id)
    await refreshSetup()
  })
  // Vanilla sends exactly `{ kind }`; only a modded choice adds `session`.
  const launch = (kind: Kind, session: SessionKind = 'vanilla', before?: () => Promise<void>) => void run(async () => {
    setStarting(true)
    try {
      // The game starts with what is on the screen, or not at all.
      if (await saving.current === false) return
      await before?.()
      await (session === 'modded' ? api.launch(kind, session) : api.launch(kind))
      await readStatus().catch(() => undefined)
    } catch (error) {
      const play = await readStatus().catch(() => null)
      // Play itself says why, with Retry.
      if (shown.current !== 'Play' || play?.state !== 'failed' || play.reason !== String(error)) throw error
    } finally {
      setStarting(false)
    }
  })
  // The one-time confirmation of a build that differs from the reviewed one,
  // or of an imported runtime whose files changed since it was trusted.
  const acceptAndPlay = (session: SessionKind) => {
    const digest = runtime?.hash
    if (runtime && digest) launch('Play', session, async () => {
      await api.accept(runtime.id, digest, runtime.wrapperChanged)
      await refreshSetup()
    })
  }
  const continueWith = (saves: LatestSaves) => void run(async () => {
    try {
      const { copied } = await api.migrateSaves(saves.source, saves.target)
      setMessage({ error: false, text: copied
        ? `Saves from ${saves.name} added. ${runtime?.name} was backed up first.`
        : `${runtime?.name} has the latest saves already.` })
    } finally {
      askAgain()
    }
  })
  /** Looks for the game first; the user is asked when there is not exactly one. */
  const findGame = () => void run(async () => {
    const copies = await api.findGame()
    const folder = copies.length === 1 ? copies[0]
      : await pickPath({ kind: 'directory', current: copies[0] ?? setup?.gameDirectory, title: 'Choose the folder with your game files' })
    // Without a dialog, the path can be typed in the settings.
    if (folder === undefined) setPage('Settings')
    if (!folder) return
    const result = await api.firstRun(folder)
    await refreshSetup()
    setMessage(result.gameFilesFound ? { error: false, text: `The game is in ${result.gameDirectory}.` }
      : { error: true, text: `The game was not found in ${folder}. Choose the folder that contains game_scarlett_master.exe.` })
  })
  /** Stop and Cancel. It has to work while a start is under way, so it does not wait its turn. */
  const stop = async () => {
    cancelled.current = true
    setEnding(true)
    try {
      await api.stop()
      await readStatus()
    } catch (error) {
      setMessage({ text: String(error), error: true })
    } finally {
      setEnding(false)
    }
  }
  /** Gets what the runtime needs. It can take minutes, so nothing else waits for it. */
  const setUp = async (id: string, command: string | null) => {
    cancelled.current = false
    setMessage(undefined)
    setSettingUp(id)
    try {
      await api.setUpRuntime(id, command)
    } catch (error) {
      if (!cancelled.current) setMessage({ text: String(error), error: true })
    }
    await refreshSetup().catch(error => setMessage({ text: String(error), error: true }))
    setSettingUp(null)
  }
  // Graphics changes are shown at once and saved in the background, one after
  // the other; a refused change returns to the saved settings with the reason.
  const saveGraphics = (next: Settings, undoing?: Step) => {
    if (!runtime || !draft) return
    const step = { runtime: runtime.id, settings: draft }
    setSteps(steps => undoing ? steps.filter(other => other !== undoing) : [...steps.slice(-49), step])
    setDraft(next)
    const before = saving.current
    const save = async () => {
      await before
      try {
        await api.settings(runtime.id, next)
        if (saving.current === saved) await refreshSetup()
        return true
      } catch (error) {
        setSteps(steps => steps.filter(other => other !== step))
        setMessage({ text: String(error), error: true })
        if (saving.current === saved) {
          setDraft(settings)
          await refreshSetup().catch(() => undefined)
        }
        return false
      }
    }
    const saved = save()
    saving.current = saved
    void saved.then(() => { if (saving.current === saved) saving.current = undefined })
  }
  const lastStep = steps.filter(step => step.runtime === runtime?.id).at(-1)
  const undo = lastStep && (() => saveGraphics(lastStep.settings, lastStep))

  const fix = message?.error ? fixFor(message.text) : undefined
  return <div className="shell" data-page={page.toLowerCase()} data-maximized={maximized || undefined}>
    <div className="backdrop" aria-hidden><div className="backdrop-art" /></div>
    <header className="topbar" onDoubleClick={event => { if (!isControl(event.target)) windowAction('maximize') }}
      onMouseDown={event => { if (event.button === 0 && event.detail === 1 && !isControl(event.target)) windowAction('drag') }}>
      <div className="brand">
        <div className="brand-mark" aria-hidden>VI</div>
        <div><strong>Launcher</strong><span>Xbox Series runtimes</span></div>
      </div>
      <nav aria-label="Launcher pages">
        {pages.map(({ title, icon: Icon }, index) => (
          <button
            key={title}
            type="button"
            onClick={() => setPage(title)}
            title={`${title} · Alt+${index + 1}`}
            aria-keyshortcuts={`Alt+${index + 1}`}
            aria-current={section(page) === title ? 'page' : undefined}
          >
            <Icon size={17} strokeWidth={1.9} /><span>{title}</span>
          </button>
        ))}
      </nav>
      <div className="topbar-end">
        {status.active && <button type="button" className="live-chip" onClick={() => setPage(page === 'Play' ? 'Diagnostics' : 'Play')}
          aria-label={`Session active: ${status.active.runtime}, ${status.active.outcome}. Open ${page === 'Play' ? 'Diagnostics' : 'Play'}`}
          title={status.active.runtime}>
          <i /><b>Live</b><span>{duration(status.active.seconds)}</span>
        </button>}
        {launcherUpdate?.available && !launcherUpdate.hidden && !setup?.needsSetup && <button type="button" className="update-chip" onClick={() => setPage('Updates')}
          aria-label={`VI Launcher ${launcherUpdate.available.version} is ${launcherUpdate.install.ready ? 'installed and waits for a restart' : 'available'}. Open Updates`}
          title={`VI Launcher ${launcherUpdate.available.version} is ${launcherUpdate.install.ready ? 'installed and waits for a restart' : 'available'}`}>
          <ArrowUpCircle size={15} /><b>{launcherUpdate.install.ready ? 'Restart' : 'Update'}</b><span>{launcherUpdate.available.version}</span>
        </button>}
        <div className="host-chip" title={setup?.mock ? 'Synthetic runtime only' : 'Audited sandbox wrappers'}>
          <ShieldCheck size={15} /><div><strong>{setup?.mock ? 'Development mode' : 'Linux desktop'}</strong>
            <span>{setup?.mock ? 'Synthetic runtime only' : 'Audited sandbox wrappers'}</span></div>
        </div>
        <Button className="tray-button" variant="ghost" size="icon" onClick={() => void run(async () => { await api.minimize() })}
          aria-label="Minimize launcher" title="Minimize launcher"><PanelTopClose /></Button>
        <div className="window-controls">
          <Button variant="ghost" size="icon" onClick={() => windowAction('minimize')} aria-label="Minimize window" title="Minimize"><Minus /></Button>
          <Button variant="ghost" size="icon" onClick={() => windowAction('maximize')} aria-label="Maximize window" title="Maximize"><Square className="maximize-icon" /></Button>
          <Button variant="ghost" size="icon" className="window-close" onClick={() => windowAction('close')} aria-label="Close window" title="Close"><X /></Button>
        </div>
      </div>
    </header>
    <main ref={scroll}>
      {setup?.needsSetup && !setup.mock ? (
        <OnboardingView setup={setup} refresh={refreshSetup} update={launcherUpdate} onUpdate={setLauncherUpdate}
          onClose={() => setPage('Play')} />
      ) : (
      <div className="content" key={page}>
      {section(page) !== page && <button type="button" className="back-link" onClick={() => setPage('Settings')}><ChevronLeft size={15} /> Settings</button>}
      {!setup || (page === 'Play' && !play) ? <><Header title={page} />{loadError ? <Notice error>{loadError}</Notice> : <Empty title="Reading runtime configuration…" />}</> : <></>}
      {setup && <>
        {page === 'Play' && play && <PlayPage setup={setup} runtime={runtime} settings={draft ?? settings} status={status} play={play} preflight={preflight} saves={saves} pending={pending} ending={ending}
          onContinue={continueWith} onCompareSaves={saves => { setComparing(saves); setPage('Saves') }}
          onDeclineSaves={saves => void run(async () => { await api.declineLatestSaves(saves.target, saves.saved); askAgain() })}
          onRuntime={chooseRuntime} onSettings={next => saveGraphics(next)} onUndo={undo} onPlay={session => launch('Play', session)} onAcceptAndPlay={acceptAndPlay} onDiagnosticPlay={session => launch('DiagnosticPlay', session)}
          onStop={() => void stop()} onPrepare={() => launch('PrepareShaders')}
          onDiagnostics={() => setPage('Diagnostics')}
          onSetUp={command => { if (runtime) void setUp(runtime.id, command) }}
          onCheckAgain={() => void run(async () => { await api.rescan(); await refreshSetup() })}
          onFindGame={findGame}
          open={setPage}
          onSessionOptions={(keepAwake, performanceProfile) => void run(async () => {
            await api.sessionOptions(keepAwake, performanceProfile)
            await refreshSetup()
          }, status.active ? 'Saved. Applies from the next session.' : undefined)}
          onPlayWithMods={enabled => void run(async () => {
            await api.setPlayWithMods(enabled)
            await refreshSetup()
          })} />}
        {page === 'Graphics' && <GraphicsPage runtime={runtime} running={Boolean(status.active)} draft={draft} change={next => saveGraphics(next)} undo={undo} pending={pending} />}
        {page === 'Runtimes' && <RuntimesPage setup={setup} pending={pending} active={Boolean(status.active)}
          select={id => void run(async () => { await api.select(id); await refreshSetup(); setPage('Play') })}
          refresh={() => void run(async () => { await api.rescan(); await refreshSetup() })}
          installation={(id, root) => void run(async () => { await api.selectInstallation(id, root); await refreshSetup() }, 'Installation selected')}
          importRuntime={(folder, descriptor, trusted) => void run(async () => {
            const id = await api.importRuntime(folder, descriptor, trusted)
            await api.select(id)
            await refreshSetup()
          }, 'Runtime imported and selected')}
          onInstalled={async (outcome, fresh) => {
            if (fresh) await api.select(outcome.id)
            await refreshSetup()
          }}
          open={setPage} />}
        {page === 'Mods' && <ModsPage pending={pending} running={Boolean(status.active || status.external)} run={run} />}
        {page === 'Updates' && <UpdatesPage mock={setup.mock} pending={pending} run={run}
          launcherUpdate={launcherUpdate} onLauncherUpdate={setLauncherUpdate} installer={installer} />}
        {page === 'Saves' && <SavesPage setup={setup} pending={pending} running={Boolean(status.active || status.external)} run={run} onSetup={refreshSetup}
          compare={comparing} onCompared={() => setComparing(null)} />}
        {page === 'Diagnostics' && <DiagnosticsPage status={status} runtime={runtime} settings={settings} pending={pending}
          devTools={setup.devTools}
          onImported={history => setStatus(current => ({ ...current, history }))}
          launchIssue={play?.state !== 'ready' && play?.state !== 'failed'} onLaunch={launch} onStop={() => void stop()} run={run} />}
        {page === 'Settings' && <SettingsPage setup={setup} pending={pending} run={run} refresh={refreshSetup} open={setPage} />}
      </>}
      </div>
      )}
    </main>
    {message && <div className="toast"><Notice error={message.error}>{message.text}</Notice>
      {fix && fix.page !== page && <Button size="sm" variant="outline" onClick={() => { setPage(fix.page); setMessage(undefined) }}>{fix.label}</Button>}
      <Button aria-label="Dismiss message" variant="ghost" size="icon" onClick={() => setMessage(undefined)}><X /></Button>
    </div>}
  </div>
}
