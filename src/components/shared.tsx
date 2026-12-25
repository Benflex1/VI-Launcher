import { ChevronDown, CircleAlert, FolderOpen, LoaderCircle, X } from 'lucide-react'
import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from 'react'
import { Button } from './ui/button'
import { cn } from '@/lib/utils'
import { api, type Preset, type Settings, type Runtime, type Session } from '@/lib/api'
import { pickPath, type PickKind } from '@/lib/picker'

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
    // Environment variables are the user's own and not part of a preset.
    ...(current.env && { env: current.env }),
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

/** Text input with an optional native Browse button. Cancelling the dialog
 * leaves the current value untouched; manual typing always remains available. */
export function PathField({ value, onChange, onPick, kind = 'directory', placeholder, ariaLabel, disabled, title }: {
  value: string
  onChange: (value: string) => void
  /** A path chosen in the dialog, which is a decision, unlike one being typed. */
  onPick?: (value: string) => void
  kind?: PickKind
  placeholder?: string
  ariaLabel: string
  disabled?: boolean
  title?: string
}) {
  const [picking, setPicking] = useState(false)
  const browse = async () => {
    setPicking(true)
    try {
      const chosen = await pickPath({ kind, current: value, title })
      if (chosen) {
        onChange(chosen)
        onPick?.(chosen)
      }
    } finally {
      setPicking(false)
    }
  }
  return <span className="path-field">
    <input className="text-input" aria-label={ariaLabel} value={value} placeholder={placeholder}
      disabled={disabled} onChange={event => onChange(event.target.value)} />
    <Button type="button" size="sm" variant="outline" disabled={disabled || picking}
      onClick={browse} title={`Browse for ${ariaLabel}`}>
      <FolderOpen size={14} /> Browse
    </Button>
  </span>
}

export function Row({ title, description, children }: { title: string; description?: string; children?: ReactNode }) {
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

/**
 * A link to a web page. The webview cannot open new windows, so the launcher
 * hands the link to the desktop browser; a failure is reported to `onError`.
 */
export function WebLink({ href, className, children, onError }: {
  href: string; className?: string; children: ReactNode; onError?: (message: string) => void
}) {
  return <a href={href} className={className} rel="noreferrer" onClick={event => {
    event.preventDefault()
    api.openWebLink(href).catch(error => onError?.(String(error)))
  }}>{children}</a>
}

const fixes = [
  [/on the Mods page/, 'Mods'],
  [/on the Saves page/, 'Saves'],
  [/on the Runtimes page/, 'Runtimes'],
  [/in Settings/, 'Settings'],
] as const

/** Backend errors name the place where they are fixed. This is the way there. */
export function fixFor(problem: string) {
  const page = fixes.find(([pattern]) => pattern.test(problem))?.[1]
  return page && { page, label: `Open ${page}` }
}
