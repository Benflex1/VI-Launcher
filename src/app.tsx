import { Activity, ArrowUpCircle, Boxes, Gamepad2, HardDrive, Minus, PanelTopClose, Puzzle, Settings2, ShieldAlert, ShieldCheck, SlidersHorizontal, Square, X } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { pickPath } from '@/lib/picker'
import { api, type Kind, type LatestSaves, type SessionKind, type Settings, type Setup, type PlayState, type Status } from '@/lib/api'
import { useController } from '@/lib/controller'
import { modsApi } from '@/lib/mods'
import { repeat } from '@/lib/repeat'
import { Button } from '@/components/ui/button'
import { PlayPage, useLatestSaves, usePreflight } from '@/components/play'
import { GraphicsPage } from '@/components/graphics'
import { SavesPage } from '@/components/saves'
import { UpdatesPage, useUpdates } from '@/components/updates'
import { useModInstalls } from '@/components/mod-browser'
import { useRuntimeInstalls } from '@/components/runtime-install'
import { RuntimesPage } from '@/components/runtimes'
import { DiagnosticsPage } from '@/components/diagnostics'
import { SettingsPage, type SettingsTarget } from '@/components/settings'
import { ModsPage } from '@/components/mods'
import { OnboardingView } from '@/components/onboarding'
import { PadKeys } from '@/components/pad-keys'
import { duration, Empty, fixFor, Mark, Notice, Page } from '@/components/shared'
import { picture, sceneOf } from '@/lib/scenes'
import { plural, t } from '@/lib/language'

const pages = [
  { title: 'Play', label: t('Play'), icon: Gamepad2 },
  { title: 'Graphics', label: t('Graphics'), icon: SlidersHorizontal },
  { title: 'Runtimes', label: t('Runtimes'), icon: Boxes },
  { title: 'Mods', label: t('Mods'), icon: Puzzle },
  { title: 'Saves', label: t('Saves'), icon: HardDrive },
  { title: 'Diagnostics', label: t('Diagnostics'), icon: Activity },
  { title: 'Settings', label: t('Settings'), icon: Settings2 },
] as const
/** Updates opens from Settings and from the rail. */
type PageName = typeof pages[number]['title'] | SettingsTarget
const section = (page: PageName) => (page === 'Updates' ? 'Settings' : page)
/** The rail and the title bars move the window, the controls on them do not. */
const isHandle = (target: EventTarget) => target instanceof Element && Boolean(target.closest('[data-drag]')) && !target.closest('button, a, input, select, summary')
const windowAction = (action: Parameters<typeof api.window>[0]) => void api.window(action).catch(() => undefined)

/** What the page shows from the click until the back end reports the same. */
const begun = (task: 'start' | 'setUp'): PlayState => ({ state: 'preparing', task, phase: t('Getting ready'), received: 0, total: 0 })
const under = (play: PlayState | null) => play !== null && ['preparing', 'running', 'stopping'].includes(play.state)
const initialStatus: Status = { play: null, gamePid: null, active: null, history: [], logs: [], external: null, notice: null }

/** What the graphics settings of a runtime were before a change. */
type Step = { runtime: string; settings: Settings }

export function App() {
  const [page, setPage] = useState<PageName>('Play')
  const [setup, setSetup] = useState<Setup | null>(null)
  const [status, setStatus] = useState(initialStatus)
  const [draft, setDraft] = useState<Settings>()
  const [steps, setSteps] = useState<Step[]>([])
  /** The change of the graphics settings that is being saved. False: it was refused. */
  const saving = useRef<Promise<boolean>>(undefined)
  const [pending, setPending] = useState(false)
  const [message, setMessage] = useState<{ text: string; error: boolean }>()
  const [loadError, setLoadError] = useState('')
  const [starting, setStarting] = useState(false)
  /** The runtime being set up from Play. */
  const [settingUp, setSettingUp] = useState<string | null>(null)
  const [ending, setEnding] = useState(false)
  /** Saves to look at before they are added, on the Saves page. */
  const [comparing, setComparing] = useState<LatestSaves | null>(null)
  const cancelled = useRef(false)
  const busy = useRef(false)
  /** Settings opens at the checks of this computer. */
  const [atSystem, setAtSystem] = useState(false)
  /** Mods opens at this one. */
  const [atMod, setAtMod] = useState<{ installation: string; id: string } | null>(null)
  /** Diagnostics opens at the report of this session. */
  const [atSession, setAtSession] = useState<string | null>(null)
  const show = useCallback((page: PageName, at: { system?: boolean; mod?: { installation: string; id: string }; session?: string } = {}) => {
    setAtSystem(at.system ?? false)
    setAtSession(at.session ?? null)
    setAtMod(at.mod ?? null)
    setPage(page)
  }, [])
  /** The runtime that a shortcut asked for, until Play is pressed for it. */
  const [wanted, setWanted] = useState<string | null>(null)
  useEffect(() => {
    const look = () => void api.askedRuntime().then(id => { if (id) setWanted(id) }).catch(() => undefined)
    look()
    return api.onAsked(look)
  }, [])
  const shown = useRef<PageName>(page)
  shown.current = page
  const wasPreparing = useRef(false)
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    const check = () => void api.windowMaximized().then(setMaximized).catch(() => undefined)
    check()
    window.addEventListener('resize', check)
    return () => window.removeEventListener('resize', check)
  }, [])
  const pad = useController()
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
  const readSetup = useCallback(async () => {
    const data = await api.setup()
    if (data.version !== 1) throw new Error('Unsupported runtime adapter contract.')
    await latestStatus.current().catch(() => undefined)
    setSetup(data)
    return data
  }, [])
  const refreshSetup = useCallback(async () => { await readSetup() }, [readSetup])
  useEffect(() => { void refreshSetup().catch(error => setLoadError(String(error))) }, [refreshSetup])
  useEffect(() => {
    return repeat(async () => {
      try {
        const play = await readStatus()
        return play?.state === 'running' ? 750 : under(play) || starting || settingUp !== null ? 400 : 2500
      } catch {
        // The launcher is busy for a moment, often because a session just
        // ended. Keep the last confirmed state and ask again soon.
        return 400
      }
    })
    // The click starts a new round, so what follows it shows at once.
  }, [readStatus, starting, settingUp])
  useEffect(() => {
    const preparing = status.active?.kind === 'PrepareShaders'
    if (wasPreparing.current && !preparing && status.history[0]?.outcome === 'Completed') {
      void refreshSetup().catch(error => setMessage({ text: String(error), error: true }))
    }
    wasPreparing.current = preparing
  }, [status.active?.kind, status.history, refreshSetup])
  useEffect(() => {
    const navigate = (event: KeyboardEvent) => {
      if (!event.altKey || event.ctrlKey || event.shiftKey || event.metaKey || document.querySelector('dialog[open]')) return
      const next = pages[Number(event.key) - 1]
      if (!next) return
      event.preventDefault()
      show(next.title)
    }
    window.addEventListener('keydown', navigate)
    return () => window.removeEventListener('keydown', navigate)
  }, [show])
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
        ? t('Saves from {other} added. {runtime} was backed up first.', { other: saves.name, runtime: runtime?.name })
        : t('{runtime} has the latest saves already.', { runtime: runtime?.name }) })
    } finally {
      askAgain()
    }
  })
  /** Looks for the game first; the user is asked when there is not exactly one. */
  const findGame = () => void run(async () => {
    const copies = await api.findGame()
    const folder = copies.length === 1 ? copies[0]
      : await pickPath({ kind: 'directory', current: copies[0] ?? setup?.gameDirectory, title: t('Choose the folder with your game files') })
    // Without a dialog, the path can be typed in the settings.
    if (folder === undefined) show('Settings')
    if (!folder) return
    const result = await api.firstRun(folder)
    await refreshSetup()
    setMessage(result.gameFilesFound ? { error: false, text: t('The game is in {folder}.', { folder: result.gameDirectory }) }
      : { error: true, text: t('The game was not found in {folder}. Choose the folder that contains game_scarlett_master.exe.', { folder }) })
  })
  /** Stop and Cancel. It has to work while a start is under way, so it does not wait its turn. */
  const stop = async () => {
    cancelled.current = true
    setEnding(true)
    try {
      await api.stop()
      // The next round asks again if the launcher is busy ending the session.
      await readStatus().catch(() => undefined)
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
  const installs = useRuntimeInstalls({
    say: (text, error = false) => setMessage({ text, error }),
    onInstalled: async ({ id }, fresh) => {
      if (fresh) await api.select(id)
      await refreshSetup()
    },
    onDeleted: refreshSetup,
  })
  const modInstalls = useModInstalls({
    say: (text, error = false) => setMessage({ text, error }),
    onInstalled: async () => (await readSetup()).playWithMods,
  })
  /** The first run takes the place of every page. */
  const welcome = Boolean(setup?.needsSetup && !setup.mock)
  // A shortcut does what the user would do: choose the runtime and press Play.
  useEffect(() => {
    if (!wanted || !setup || !status.play || pending) return
    const is = status.active ?? (under(status.play) ? { runtimeId: setup.prefs.selected, runtime: runtime?.name } : null)
    if (!welcome && !is && setup.runtimes.some(({ id }) => id === wanted)) {
      show('Play')
      // Play is pressed on its page, which knows about the mods.
      if (setup.prefs.selected !== wanted) void run(async () => {
        try {
          await api.select(wanted)
          await refreshSetup()
        } catch (error) {
          setWanted(null)
          throw error
        }
      })
      return
    }
    setWanted(null)
    if (welcome) return
    show('Play')
    if (is && is.runtimeId !== wanted) setMessage({ error: true, text: t('{runtime} is still running. Stop it first.', { runtime: is.runtime }) })
    if (!is) setMessage({ error: true, text: t('The runtime of this shortcut is no longer here. Choose another one.') })
  }, [wanted, setup, status, pending, welcome])
  const updates = useUpdates({
    on: setup !== null && !setup.mock && !welcome, atMods: page === 'Mods', installs, modInstalls,
    say: (text, error = false) => setMessage({ text, error }),
  })
  const { launcher, count } = updates
  /** Only the restart is left to do. */
  const restart = count === 1 && launcher?.available && launcher.install.ready === launcher.available.version
  const lastStep = steps.filter(step => step.runtime === runtime?.id).at(-1)
  const undo = lastStep && (() => saveGraphics(lastStep.settings, lastStep))

  const fix = message?.error ? fixFor(message.text) : undefined
  const ready = !setup?.health.some(check => !check.available && runtime?.requires.includes(check.id))
  const system = setup?.mock ? t('Test mode') : ready ? t('System ready') : t('System needs a look')
  /** The place of the runtime. The other pages lie on it as a sheet. */
  const scene = setup && sceneOf(welcome ? null : runtime?.id)
  const open = welcome || page === 'Play'
  return <div className="shell" data-maximized={maximized || undefined} data-full={setup?.fullScreen || undefined} data-open={open || undefined}
    onDoubleClick={event => { if (isHandle(event.target) && !setup?.fullScreen) windowAction('maximize') }}
    onMouseDown={event => { if (event.button === 0 && event.detail === 1 && isHandle(event.target)) windowAction('drag') }}>
    {scene && <div className="scene" key={scene} data-place={scene} aria-hidden style={{ backgroundImage: picture(scene) }} />}
    <aside className="rail" data-drag>
      <div className="brand"><Mark /><p>Pierhead</p></div>
      {!welcome && <nav aria-label={t('Launcher pages')}>
        {pages.map(({ title, label, icon: Icon }, index) => <button key={title} type="button" onClick={() => show(title)}
          title={`${label} (Alt+${index + 1})`} aria-keyshortcuts={`Alt+${index + 1}`} aria-current={section(page) === title ? 'page' : undefined}>
          <Icon size={18} /><span>{label}</span>
        </button>)}
      </nav>}
      {pad && <PadKeys pad={pad} pages={!welcome} />}
      <div className="rail-end">
        {status.active && <button type="button" className="good" title={status.active.runtime} onClick={() => show(page === 'Play' ? 'Diagnostics' : 'Play')}
          aria-label={page === 'Play' ? t('Session active: {runtime}. Open Diagnostics', { runtime: status.active.runtime }) : t('Session active: {runtime}. Open Play', { runtime: status.active.runtime })}>
          <Activity size={17} /><span>{t('Playing, {time}', { time: duration(status.active.seconds) })}</span>
        </button>}
        {count > 0 && !welcome && <button type="button" onClick={() => show('Updates')}
          title={restart ? t('Pierhead {version} is installed and waits for a restart', { version: launcher.available?.version }) : t('Open Updates')}>
          <ArrowUpCircle size={17} /><span>{restart ? t('Restart to update') : plural(count, '{count} update', '{count} updates')}</span>
        </button>}
        {setup && !welcome && <button type="button" className={ready ? 'good' : 'warn'} title={system} onClick={() => show('Settings', { system: true })}>
          {ready ? <ShieldCheck size={17} /> : <ShieldAlert size={17} />}<span>{system}</span>
        </button>}
      </div>
    </aside>
    <main className={open ? undefined : 'sheet'}>
      {setup && welcome
        ? <OnboardingView setup={setup} installs={installs} refresh={refreshSetup} update={launcher} onUpdate={updates.setLauncher} onClose={() => show('Play')} />
        : !setup || (page === 'Play' && !play)
          ? <Page title={pages.find(({ title }) => title === section(page))?.label ?? ''}>{loadError ? <Notice error>{loadError}</Notice> : <Empty title={t('Reading your settings…')} />}</Page>
          : <>
            {page === 'Play' && play && <PlayPage setup={setup} runtime={runtime} settings={draft ?? settings} status={status} play={play} preflight={preflight} saves={saves} pending={pending} ending={ending}
              onContinue={continueWith} onCompareSaves={saves => { setComparing(saves); show('Saves') }}
              onDeclineSaves={saves => void run(async () => { await api.declineLatestSaves(saves.target, saves.saved); askAgain() })}
              onRuntime={chooseRuntime} onSettings={next => saveGraphics(next)} onUndo={undo} onPlay={session => launch('Play', session)} onAcceptAndPlay={acceptAndPlay} onDiagnosticPlay={session => launch('DiagnosticPlay', session)}
              onTakeModsBack={() => launch('Play', 'modded', modsApi.takeBack)}
              onGoBack={session => { if (runtime) launch('Play', session, async () => { await api.goBackRuntime(runtime.id); await refreshSetup() }) }}
              onStop={() => void stop()} onPrepare={() => launch('PrepareShaders')}
              onDiagnostics={session => show('Diagnostics', { session })}
              onSetUp={command => { if (runtime) void setUp(runtime.id, command) }}
              onCheckAgain={() => void run(async () => { await api.rescan(); await refreshSetup() })}
              onFindGame={findGame}
              wanted={wanted !== null && wanted === runtime?.id} onWanted={() => setWanted(null)}
              open={show}
              onPlayWithMods={enabled => void run(async () => {
                await api.setPlayWithMods(enabled)
                await refreshSetup()
              })} />}
            {page === 'Graphics' && <GraphicsPage runtime={runtime} running={Boolean(status.active)} draft={draft} change={next => saveGraphics(next)} undo={undo} pending={pending} />}
            {page === 'Runtimes' && <RuntimesPage setup={setup} installs={installs} pending={pending} active={Boolean(status.active)} run={run}
              select={id => void run(async () => { await api.select(id); await refreshSetup(); show('Play') })}
              refresh={() => void run(async () => { await api.rescan(); await refreshSetup() })}
              installation={(id, root) => void run(async () => { await api.selectInstallation(id, root); await refreshSetup() }, t('Installation selected'))}
              importRuntime={(folder, descriptor, trusted) => void run(async () => {
                const id = await api.importRuntime(folder, descriptor, trusted)
                await api.select(id)
                await refreshSetup()
              }, t('Runtime imported and selected'))}
              restore={({ runtimeId, root, name }) => void run(async () => {
                await api.restoreRuntime(runtimeId, root)
                await refreshSetup()
              }, t('{name} is back', { name }))}
              open={show} />}
            {page === 'Mods' && <ModsPage pending={pending} running={Boolean(status.active || status.external)} installs={modInstalls} run={run} at={atMod} say={text => setMessage({ text, error: true })} />}
            {page === 'Updates' && <UpdatesPage updates={updates} installs={installs} modInstalls={modInstalls} run={run} pending={pending} playing={Boolean(status.active || status.external)}
              mock={setup.mock} back={() => show('Settings')} openMod={(installation, id) => show('Mods', { mod: { installation, id } })} />}
            {page === 'Saves' && <SavesPage setup={setup} pending={pending} running={Boolean(status.active || status.external)} run={run} onSetup={refreshSetup}
              compare={comparing} onCompared={() => setComparing(null)} />}
            {page === 'Diagnostics' && <DiagnosticsPage key={atSession} at={atSession} status={status} runtime={runtime} settings={settings} pending={pending}
              devTools={setup.devTools}
              onImported={history => setStatus(current => ({ ...current, history }))}
              launchIssue={play?.state !== 'ready' && play?.state !== 'failed'} onLaunch={launch} onStop={() => void stop()} run={run} />}
            {page === 'Settings' && <SettingsPage key={String(atSystem)} setup={setup} pending={pending} playing={Boolean(status.active)} atSystem={atSystem} run={run} refresh={refreshSetup} open={show} />}
          </>}
      {message && <div className="toast"><Notice error={message.error}>{message.text}</Notice>
        {fix && fix.page !== page && <Button size="sm" variant="secondary" onClick={() => { show(fix.page); setMessage(undefined) }}>{fix.label}</Button>}
        <Button aria-label={t('Dismiss message')} variant="quiet" size="icon" onClick={() => setMessage(undefined)}><X /></Button>
      </div>}
    </main>
    <div className="window-controls">
      {/* Over the whole screen there is nothing to put the window beside. */}
      {!setup?.fullScreen && <>
        <button type="button" onClick={() => void run(async () => { await api.minimize() })} aria-label={t('Minimize launcher')} title={t('Hide in the tray')}><PanelTopClose size={16} /></button>
        <button type="button" onClick={() => windowAction('minimize')} aria-label={t('Minimize window')} title={t('Minimize')}><Minus size={16} /></button>
        <button type="button" onClick={() => windowAction('maximize')} aria-label={t('Maximize window')} title={t('Maximize')}><Square size={13} /></button>
      </>}
      <button type="button" className="window-close" onClick={() => windowAction('close')} aria-label={t('Close window')} title={t('Close')}><X size={17} /></button>
    </div>
  </div>
}
