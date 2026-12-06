import { ChevronDown, CircleAlert, LoaderCircle, X } from 'lucide-react'
import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from 'react'
import { Button } from './ui/button'
import { cn } from '@/lib/utils'
import { api, type Preset, type Settings, type Runtime, type Session } from '@/lib/api'

export type Run = (action: () => Promise<void>, label?: string) => Promise<void>

export function availablePresets(runtime: Runtime): Preset[] {
  const named = ['Recommended', 'Quality', 'Balanced', 'Performance'] as const
  return [...named.filter(preset => runtime.presets[preset] !== undefined), 'Custom']
}

export const formatBytes = (bytes: number | null | undefined) => {
  if (bytes == null) return '—'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KiB`
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MiB`
  return `${(bytes / 1024 ** 3).toFixed(2)} GiB`
}

export const formatDate = (seconds: number) => new Date(seconds * 1000).toLocaleString(undefined, {
  dateStyle: 'medium', timeStyle: 'short',
})

export const duration = (seconds: number) => seconds >= 60
  ? `${Math.floor(seconds / 60)}m ${seconds % 60}s` : `${seconds}s`

export const metric = (value: number | null | undefined, unit = '') => value == null
  ? '—' : `${value.toFixed(1)}${unit && ` ${unit}`}`

export function resolvePreset(runtime: Runtime, current: Settings, preset: Preset): Settings {
  if (preset === 'Custom') return { ...current, preset }
  const mode = runtime.presets[preset]
  if (!mode) return current
  return {
    preset,
    mode,
    options: Object.fromEntries(runtime.options.map(option => [option.id, option.default])),
  }
}

export function Header({ title, description, actions }: { title: string; description?: string; actions?: ReactNode }) {
  return <header className="page-header">
    <div><h1>{title}</h1>{description && <p>{description}</p>}</div>
    {actions && <div className="actions">{actions}</div>}
  </header>
}

export function Select({ className, children, ...props }: ComponentProps<'select'>) {
  return <span className={cn('select-wrap', className)}>
    <select {...props}>{children}</select><ChevronDown size={15} aria-hidden />
  </span>
}

export function Row({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
  return <div className="setting-row"><div><strong>{title}</strong>{description && <p>{description}</p>}</div>{children}</div>
}

export function Notice({ children, error = false }: { children: ReactNode; error?: boolean }) {
  return <div className={cn('notice', error && 'notice-error')} role={error ? 'alert' : 'status'}>
    <CircleAlert size={16} aria-hidden /><span>{children}</span>
  </div>
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="empty"><strong>{title}</strong>{children && <p>{children}</p>}</div>
}

export function BusyButton({ busy, children, ...props }: ComponentProps<typeof Button> & { busy?: boolean }) {
  return <Button {...props} disabled={props.disabled || busy}>{busy && <LoaderCircle className="animate-spin" />}{children}</Button>
}

/** Shows the saved log of a finished session in a modal dialog. */
export function SessionLogDialog({ session, onClose }: { session: Session; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [lines, setLines] = useState<string[] | null>(null)
  const [problem, setProblem] = useState('')
  const [filter, setFilter] = useState('')
  useEffect(() => {
    dialog.current?.showModal()
    let current = true
    api.sessionLog(session.id).then(result => { if (current) setLines(result) })
      .catch(error => { if (current) setProblem(String(error)) })
    return () => { current = false }
  }, [session.id])
  const shown = lines?.filter(line => line.toLowerCase().includes(filter.toLowerCase())) ?? []
  return <dialog ref={dialog} className="confirm-dialog log-dialog" onClose={onClose} aria-label="Session log">
    <div className="section-title"><h2>Session log</h2>
      <Button variant="ghost" size="icon" aria-label="Close log" onClick={() => dialog.current?.close()}><X /></Button>
    </div>
    <p>{session.runtime} · {formatDate(session.started)} · {session.outcome}{lines ? ` · last ${lines.length} lines` : ''}</p>
    {session.explanation && <Notice error>{session.explanation}</Notice>}
    {problem ? <Notice error>{problem}</Notice> : <>
      <input aria-label="Filter log" className="text-input" placeholder="Filter log" value={filter} onChange={event => setFilter(event.target.value)} />
      <pre tabIndex={0}>{lines === null ? 'Reading log…' : shown.length ? shown.join('\n') : filter ? 'No matching log lines.' : 'The log is empty.'}</pre>
    </>}
  </dialog>
}
