import { Activity, Boxes, Download, Gamepad2, HardDrive, ShieldCheck, SlidersHorizontal, X } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { api, type Kind, type Preset, type Settings, type Setup, type Status } from './lib/api'
import { Button } from './components/ui/button'
import { PlayPage } from './components/play'
import { GraphicsPage } from './components/graphics'
import { RuntimesPage, SavesPage, UpdatesPage } from './components/library'
import { DiagnosticsPage } from './components/diagnostics'
import { Empty, Header, Notice, resolvePreset } from './components/shared'
import './index.css'

const pages = [
  { title: 'Play', icon: Gamepad2 },
  { title: 'Graphics', icon: SlidersHorizontal },
  { title: 'Runtimes', icon: Boxes },
  { title: 'Updates', icon: Download },
  { title: 'Saves', icon: HardDrive },
  { title: 'Diagnostics', icon: Activity },
] as const
type Page = typeof pages[number]['title']

const initialStatus: Status = { gamePid: null, active: null, history: [], logs: [], external: null, notice: null }

function App() {
  const [page, setPage] = useState<Page>('Play')
  const [setup, setSetup] = useState<Setup | null>(null)
  const [status, setStatus] = useState(initialStatus)
  const [draft, setDraft] = useState<Settings>()
  const [pending, setPending] = useState(false)
  const [message, setMessage] = useState<{ text: string; error: boolean }>()
  const [loadError, setLoadError] = useState('')
  const busy = useRef(false)
  const scroll = useRef<HTMLElement>(null)
  const refreshSetup = useCallback(async () => {
    const data = await api.setup()
    if (data.version !== 1) throw new Error('Unsupported runtime adapter contract.')
    setSetup(data)
  }, [])
  useEffect(() => {
    void refreshSetup().catch(error => setLoadError(String(error)))
    let canceled = false
    let timer: ReturnType<typeof setTimeout>
    const poll = async () => {
      try {
        const next = await api.status()
        if (!canceled) setStatus(next)
      } catch {
        // Keep the last confirmed state while the desktop bridge reconnects.
      } finally {
        if (!canceled) timer = setTimeout(poll, 750)
      }
    }
    void poll()
    return () => { canceled = true; clearTimeout(timer) }
  }, [refreshSetup])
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
  const launch = (kind: Kind) => void run(async () => {
    await api.launch(kind)
    setStatus(await api.status())
  })
  const stop = () => void run(async () => { await api.stop(); setStatus(await api.status()) })
  const dirty = Boolean(draft && settings && JSON.stringify(draft) !== JSON.stringify(settings))

  return <div className="shell">
    <aside className="sidebar">
      <div className="brand"><div className="brand-mark" aria-hidden>VI</div><div><strong>VI Launcher</strong><span>Xbox Series runtimes</span></div></div>
      <nav aria-label="Launcher pages">
        {pages.map(({ title, icon: Icon }, index) => <button key={title} type="button" onClick={() => setPage(title)}
          title={`${title} · Alt+${index + 1}`} aria-keyshortcuts={`Alt+${index + 1}`} aria-current={page === title ? 'page' : undefined}><Icon size={18} strokeWidth={1.8} /><span>{title}</span></button>)}
      </nav>
      <div className="sidebar-footer">
        <ShieldCheck size={17} /><div><strong>{setup?.mock ? 'Development mode' : 'Linux desktop'}</strong>
          <span>{setup?.mock ? 'Synthetic runtime only' : 'Audited sandbox wrappers'}</span></div>
      </div>
    </aside>
    <main ref={scroll}><div className="content">
      {!setup ? <><Header title={page} />{loadError ? <Notice error>{loadError}</Notice> : <Empty title="Reading runtime configuration…" />}</> : <>
        {page === 'Play' && <PlayPage setup={setup} runtime={runtime} settings={settings} status={status} pending={pending}
          onRuntime={chooseRuntime} onPreset={choosePreset} onPlay={() => launch('Play')}
          onStop={stop}
          onDiagnostics={() => setPage('Diagnostics')} />}
        {page === 'Graphics' && <GraphicsPage runtime={runtime} draft={draft} change={setDraft} dirty={dirty} pending={pending}
          save={() => void run(async () => {
            if (!runtime || !draft) return
            await api.settings(runtime.id, draft)
            await refreshSetup()
          }, 'Graphics settings saved')} />}
        {page === 'Runtimes' && <RuntimesPage setup={setup} pending={pending} active={Boolean(status.active)} select={chooseRuntime}
          rollback={() => void run(async () => { await api.rollback(); await refreshSetup() }, 'Runtime selection restored')}
          refresh={() => void run(async () => { await api.rescan(); await refreshSetup() })} />}
        {page === 'Updates' && <UpdatesPage key={runtime?.id} runtime={runtime} mock={setup.mock} pending={pending} run={run} onActivate={refreshSetup} />}
        {page === 'Saves' && <SavesPage pending={pending} running={Boolean(status.active || status.external)} run={run} />}
        {page === 'Diagnostics' && <DiagnosticsPage status={status} runtime={runtime} settings={settings} pending={pending}
          launchIssue={Boolean(status.external || runtime?.launchIssue || setup.health.some(([, ok]) => !ok))} onLaunch={launch} onStop={stop} run={run} />}
      </>}
    </div></main>
    {message && <div className="toast"><Notice error={message.error}>{message.text}</Notice>
      <Button aria-label="Dismiss message" variant="ghost" size="icon" onClick={() => setMessage(undefined)}><X /></Button>
    </div>}
  </div>
}

createRoot(document.getElementById('root')!).render(<App />)
