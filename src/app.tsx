import { Activity, ArrowUpCircle, Boxes, ChevronLeft, Gamepad2, HardDrive, Puzzle, Settings2, ShieldCheck, SlidersHorizontal, X, PanelTopClose, Minus, Square } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { api, type Kind, type LauncherUpdate, type Preset, type SessionKind, type Settings, type Setup, type Status } from '@/lib/api'
import { Button } from '@/components/ui/button'
import { PlayPage } from '@/components/play'
import { GraphicsPage } from '@/components/graphics'
import { SavesPage, UpdatesPage } from '@/components/library'
import { RuntimesPage } from '@/components/runtimes'
import { DiagnosticsPage } from '@/components/diagnostics'
import { SettingsPage, type SettingsTarget } from '@/components/settings'
import { ModsPage } from '@/components/mods'
import { OnboardingView } from '@/components/onboarding'
import { duration, Empty, Header, Notice, resolvePreset } from '@/components/shared'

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
/** Backend errors name the place where they are fixed; the toast opens it. */
const fixes: [RegExp, Page, string][] = [
  [/on the Mods page/, 'Mods', 'Open Mods'],
  [/on the Saves page/, 'Saves', 'Open Saves'],
  [/on the Runtimes page/, 'Runtimes', 'Open Runtimes'],
  [/in Settings/, 'Settings', 'Open Settings'],
]

const isControl = (target: EventTarget) => target instanceof Element && Boolean(target.closest('button, a, input, select, summary'))
const windowAction = (action: Parameters<typeof api.window>[0]) => void api.window(action).catch(() => undefined)

const initialStatus: Status = { gamePid: null, active: null, history: [], logs: [], external: null, notice: null }

export function App() {
  const [page, setPage] = useState<Page>('Play')
  const [setup, setSetup] = useState<Setup | null>(null)
  const [status, setStatus] = useState(initialStatus)
  const [draft, setDraft] = useState<Settings>()
  const [pending, setPending] = useState(false)
  const [message, setMessage] = useState<{ text: string; error: boolean }>()
  const [loadError, setLoadError] = useState('')
  const [launcherUpdate, setLauncherUpdate] = useState<LauncherUpdate | null>(null)
  const busy = useRef(false)
  const scroll = useRef<HTMLElement>(null)
  const wasPreparing = useRef(false)
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    const check = () => setMaximized(window.innerWidth >= screen.availWidth && window.innerHeight >= screen.availHeight)
    check()
    window.addEventListener('resize', check)
    return () => window.removeEventListener('resize', check)
  }, [])
  const refreshSetup = useCallback(async () => {
    const data = await api.setup()
    if (data.version !== 1) throw new Error('Unsupported runtime adapter contract.')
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
      if (!canceled) setLauncherUpdate(checked)
    }).catch(() => undefined)
    return () => { canceled = true }
  }, [])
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
          const next = await api.status(page === 'Diagnostics')
          if (!canceled) setStatus(next)
          delay = next.active ? 750 : 2500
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
  }, [page])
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
  const choosePreset = (preset: Preset) => void run(async () => {
    if (!runtime || !settings) return
    await api.settings(runtime.id, resolvePreset(runtime, settings, preset))
    await refreshSetup()
  }, 'Graphics preset saved')
  // Vanilla sends exactly `{ kind }`; only a modded choice adds `session`.
  const launch = (kind: Kind, session: SessionKind = 'vanilla') => void run(async () => {
    await (session === 'modded' ? api.launch(kind, session) : api.launch(kind))
    setStatus(await api.status(page === 'Diagnostics'))
  })
  // The one-time confirmation of a build that differs from the reviewed one,
  // or of an imported runtime whose files changed since it was trusted.
  const acceptAndPlay = (session: SessionKind) => void run(async () => {
    if (!runtime?.hash) return
    await api.accept(runtime.id, runtime.hash, runtime.wrapperChanged)
    await refreshSetup()
    await (session === 'modded' ? api.launch('Play', session) : api.launch('Play'))
    setStatus(await api.status(page === 'Diagnostics'))
  })
  const stop = () => void run(async () => { await api.stop(); setStatus(await api.status(page === 'Diagnostics')) })
  // Graphics changes are shown at once and saved in the background; a
  // refused change returns to the saved settings with the reason.
  const saveGraphics = (next: Settings) => {
    if (!runtime) return
    setDraft(next)
    void api.settings(runtime.id, next).then(refreshSetup).catch(error => {
      setDraft(settings)
      setMessage({ text: String(error), error: true })
    })
  }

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
        {launcherUpdate?.available && !launcherUpdate.hidden && <button type="button" className="update-chip" onClick={() => setPage('Updates')}
          aria-label={`VI Launcher ${launcherUpdate.available.version} is available. Open Updates`}
          title={`VI Launcher ${launcherUpdate.available.version} is available`}>
          <ArrowUpCircle size={15} /><b>Update</b><span>{launcherUpdate.available.version}</span>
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
        <OnboardingView setup={setup} run={run} refresh={refreshSetup}
          onClose={() => setPage('Play')} />
      ) : (
      <div className="content" key={page}>
      {section(page) !== page && <button type="button" className="back-link" onClick={() => setPage('Settings')}><ChevronLeft size={15} /> Settings</button>}
      {!setup ? <><Header title={page} />{loadError ? <Notice error>{loadError}</Notice> : <Empty title="Reading runtime configuration…" />}</> : <></>}
      {setup && <>
        {page === 'Play' && <PlayPage setup={setup} runtime={runtime} settings={settings} status={status} pending={pending} refresh={refreshSetup}
          onRuntime={chooseRuntime} onPreset={choosePreset} onPlay={session => launch('Play', session)} onAcceptAndPlay={acceptAndPlay} onDiagnosticPlay={session => launch('DiagnosticPlay', session)}
          onStop={stop} onPrepare={() => launch('PrepareShaders')}
          onDiagnostics={() => setPage('Diagnostics')}
          onSessionOptions={(keepAwake, performanceProfile) => void run(async () => {
            await api.sessionOptions(keepAwake, performanceProfile)
            await refreshSetup()
          }, status.active ? 'Saved. Applies from the next session.' : undefined)}
          onPlayWithMods={enabled => void run(async () => {
            await api.setPlayWithMods(enabled)
            await refreshSetup()
          })} />}
        {page === 'Graphics' && <GraphicsPage runtime={runtime} running={Boolean(status.active)} draft={draft} change={saveGraphics} pending={pending} />}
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
          launcherUpdate={launcherUpdate} onLauncherUpdate={setLauncherUpdate} />}
        {page === 'Saves' && <SavesPage setup={setup} pending={pending} running={Boolean(status.active || status.external)} run={run} onSetup={refreshSetup} />}
        {page === 'Diagnostics' && <DiagnosticsPage status={status} runtime={runtime} settings={settings} pending={pending}
          devTools={setup.devTools}
          onImported={history => setStatus(current => ({ ...current, history }))}
          launchIssue={Boolean(status.external || runtime?.launchIssue || setup.health.some(cap => !cap.available && runtime?.requires.includes(cap.id)))} onLaunch={launch} onStop={stop} run={run} />}
        {page === 'Settings' && <SettingsPage setup={setup} pending={pending} run={run} refresh={refreshSetup} open={setPage} />}
      </>}
      </div>
      )}
    </main>
    {message && <div className="toast"><Notice error={message.error}>{message.text}</Notice>
      {message.error && fixes.filter(([pattern, target]) => pattern.test(message.text) && target !== page).slice(0, 1).map(([, target, label]) =>
        <Button key={target} size="sm" variant="outline" onClick={() => { setPage(target); setMessage(undefined) }}>{label}</Button>)}
      <Button aria-label="Dismiss message" variant="ghost" size="icon" onClick={() => setMessage(undefined)}><X /></Button>
    </div>}
  </div>
}
