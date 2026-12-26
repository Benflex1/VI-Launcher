import { clsx } from 'clsx'
import { Ban, Check, ChevronLeft, CircleAlert, CircleX, FolderOpen, Info, LoaderCircle, TriangleAlert, X } from 'lucide-react'
import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from 'react'
import { Button } from './ui/button'
import { api, type Session } from '@/lib/api'
import { pickPath, type PickKind } from '@/lib/picker'
import { cover, picture, sceneOf } from '@/lib/scenes'
import { locale, plural, said, t } from '@/lib/language'

export type Run = (action: () => Promise<void>, label?: string) => Promise<void>

export const formatBytes = (bytes: number | null | undefined) => {
  if (bytes == null) return '—'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KiB`
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MiB`
  return `${(bytes / 1024 ** 3).toFixed(2)} GiB`
}

export const formatDate = (seconds: number) => new Date(seconds * 1000).toLocaleString(locale(), {
  dateStyle: 'medium', timeStyle: 'short',
})

/** A day that somebody published something, from `2026-12-22` or a longer date. */
export const formatDay = (date: string) => {
  const at = new Date(`${date.slice(0, 10)}T12:00`)
  return Number.isNaN(at.getTime()) ? date : at.toLocaleDateString(locale(), { dateStyle: 'medium' })
}

export const duration = (seconds: number) => {
  const minutes = Math.floor(seconds / 60)
  return minutes >= 60 ? t('{hours} h {minutes} min', { hours: Math.floor(minutes / 60), minutes: minutes % 60 })
    : minutes ? t('{minutes} min {seconds} s', { minutes, seconds: seconds % 60 }) : t('{seconds} s', { seconds })
}

export const metric = (value: number | null | undefined, unit = '') => value == null
  ? '—' : `${value.toFixed(1)}${unit && ` ${unit}`}`

const outcomes: Record<string, string> = { Running: t('Running'), Completed: t('Completed'), Stopped: t('Stopped'), Failed: t('Failed') }
export const outcomeName = (outcome: string) => outcomes[outcome] ?? outcome

/** A name with its version, unless the name says it already. */
export const withVersion = (name: string, version?: string | null) =>
  !version || name.toLowerCase().includes(version.toLowerCase()) ? name : `${name} ${version}`

/** A page: its title bar, which also moves the window, and what it shows. */
export function Page({ title, back, actions, tabs, layout, children }: {
  title: string
  /** Where the page was opened from. */
  back?: { label: string; open: () => void }
  actions?: ReactNode
  /** The parts of the page, under its title. */
  tabs?: ReactNode
  /** `fixed`: its parts scroll by themselves. */
  layout?: 'wide' | 'fixed'
  children: ReactNode
}) {
  return <>
    <header className="bar" data-drag>
      {back && <Button className="back" variant="quiet" size="icon" aria-label={back.label} title={back.label} onClick={back.open}><ChevronLeft /></Button>}
      <h1>{title}</h1>
      {actions}
    </header>
    {tabs}
    <div className={clsx('page', layout && `page-${layout}`)}>{children}</div>
  </>
}

/** A part of a page. `aside` stands at the end of its heading. */
export function Section({ title, label = title, aside, children }: {
  title?: string; label?: string; aside?: ReactNode; children?: ReactNode
}) {
  return <section className="section" aria-label={label}>
    {title && <div className="section-title"><h2>{title}</h2>{aside}</div>}
    {children}
  </section>
}

const symbols = { good: Check, warn: TriangleAlert, bad: CircleX, ended: Ban }

/** What something is in: a word and a symbol, never only a colour.
 * No text here is a span: WebKitGTK does not give screen readers the text of a
 * span that a flex box or a grid lays out. qa/layout-check.mjs looks for them. */
export function State({ tone, children }: { tone: keyof typeof symbols; children: ReactNode }) {
  const Symbol = symbols[tone]
  return <div className={clsx('state', tone)}><Symbol aria-hidden /><div>{children}</div></div>
}

/** A P whose opening is the sun behind the deck of a pier; the same shape as packaging/linux/pierhead.svg. */
export const Mark = () => <svg viewBox="0 0 126 172" aria-hidden><path fillRule="evenodd" d="M0 172V0h68a58 58 0 0 1 0 116H38v56zM36 75h62a31 31 0 0 0-62 0z" /></svg>

/** The picture of a runtime, small. */
export function Cover({ runtime }: { runtime: string }) {
  return <span className="cover" aria-hidden style={{ backgroundImage: cover(sceneOf(runtime)) }} />
}

/** The name of what the details are about, on the picture of its runtime. */
export function Banner({ runtime, low, children }: { runtime: string; low?: boolean; children: ReactNode }) {
  return <header className={clsx('banner', low && 'banner-low')} style={{ backgroundImage: picture(sceneOf(runtime)) }}>{children}</header>
}

/** On or off, saved at once. */
export function Toggle({ children, ...props }: ComponentProps<'input'>) {
  return <label className="toggle">{children}<input type="checkbox" {...props} /></label>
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
    <Button variant="secondary" disabled={disabled || picking} onClick={browse} title={t('Browse for {what}', { what: ariaLabel })}>
      <FolderOpen /> {t('Browse')}
    </Button>
  </span>
}

export function Row({ title, description, children }: { title: string; description?: ReactNode; children?: ReactNode }) {
  return <div className="row"><div><strong>{title}</strong>{description && <p>{typeof description === 'string' ? said(description) : description}</p>}</div>{children}</div>
}

/** A part of a page that is folded away. WebKitGTK does not tell screen readers
 * what a summary is, so it says itself that it is a button and whether it is open. */
export function More({ summary, open = false, onOpen, children }: { summary: ReactNode; open?: boolean; onOpen?: () => void; children: ReactNode }) {
  const [shown, setShown] = useState(open)
  return <details className="more" open={open} onToggle={event => {
    setShown(event.currentTarget.open)
    if (event.currentTarget.open) onOpen?.()
  }}>
    <summary role="button" aria-expanded={shown}>{summary}</summary>
    {children}
  </details>
}

export function Notice({ children, error = false }: { children: ReactNode; error?: boolean }) {
  const Symbol = error ? CircleAlert : Info
  return <div className={clsx('notice', error && 'notice-error')} role={error ? 'alert' : 'status'}>
    <Symbol aria-hidden /><div>{typeof children === 'string' ? said(children) : children}</div>
  </div>
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="empty"><strong>{title}</strong>{children && <p>{typeof children === 'string' ? said(children) : children}</p>}</div>
}

export function BusyButton({ busy, children, ...props }: ComponentProps<typeof Button> & { busy?: boolean }) {
  return <Button {...props} disabled={props.disabled || busy}>{busy && <LoaderCircle className="spin" />}{children}</Button>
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
  return <dialog ref={dialog} className="dialog dialog-wide" onClose={onClose} aria-label={t('Session log')}>
    <div className="section-title"><h2>{t('Session log')}</h2>
      <Button variant="quiet" size="icon" aria-label={t('Close log')} onClick={() => dialog.current?.close()}><X /></Button>
    </div>
    <p>{session.runtime}, {formatDate(session.started)}, {outcomeName(session.outcome)}{lines && `, ${plural(lines.length, 'last {count} line', 'last {count} lines')}`}</p>
    {session.explanation && <Notice error>{session.explanation}</Notice>}
    {problem ? <Notice error>{problem}</Notice> : <>
      <input aria-label={t('Filter log')} className="text-input" placeholder={t('Filter log')} value={filter} onChange={event => setFilter(event.target.value)} />
      <pre className="log" tabIndex={0}>{lines === null ? t('Reading log…') : shown.length ? shown.join('\n') : filter ? t('No matching log lines.') : t('The log is empty.')}</pre>
    </>}
  </dialog>
}

/**
 * A link to a web page. The webview cannot open new windows, so the launcher
 * hands the link to the desktop browser; a failure is reported to `onError`.
 */
export function WebLink({ href, className, title, children, onError }: {
  href: string; className?: string; title?: string; children: ReactNode; onError?: (message: string) => void
}) {
  return <a href={href} className={className} title={title} rel="noreferrer" onClick={event => {
    event.preventDefault()
    api.openWebLink(href).catch(error => onError?.(String(error)))
  }}>{children}</a>
}

const fixes = [
  [/on the Graphics page/, 'Graphics', t('Open Graphics')],
  [/on the Mods page/, 'Mods', t('Open Mods')],
  [/on the Saves page/, 'Saves', t('Open Saves')],
  [/on the Runtimes page/, 'Runtimes', t('Open Runtimes')],
  [/in Settings/, 'Settings', t('Open Settings')],
] as const

/** Backend errors name the place where they are fixed. This is the way there. */
export function fixFor(problem: string) {
  const [, page, label] = fixes.find(([pattern]) => pattern.test(problem)) ?? []
  return page && label && { page, label }
}
