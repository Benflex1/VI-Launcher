import { clsx } from 'clsx'
import { Check, ChevronDown, Ellipsis } from 'lucide-react'
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from 'react'
import { t } from '@/lib/language'

/** Between a button and what it opens, and between that and the window's edge. */
const GAP = 6
const EDGE = 12

/** What a button opens lies over the page, under the button or above it where
 * there is more room. It goes away when the user turns to something else. */
function usePopup(open: boolean, close: () => void) {
  const anchor = useRef<HTMLDivElement>(null)
  const popup = useRef<HTMLDivElement>(null)
  const [style, setStyle] = useState<CSSProperties>()
  useLayoutEffect(() => {
    if (!open || !anchor.current || !popup.current) return setStyle(undefined)
    const from = anchor.current.getBoundingClientRect()
    const width = Math.max(from.width, popup.current.offsetWidth)
    const below = innerHeight - from.bottom - GAP - EDGE
    const above = from.top - GAP - EDGE
    const up = popup.current.scrollHeight > below && above > below
    const next = {
      left: Math.max(EDGE, Math.min(from.left, innerWidth - width - EDGE)),
      minWidth: from.width,
      maxHeight: Math.min(up ? above : below, 440),
      ...(up ? { bottom: innerHeight - from.top + GAP } : { top: from.bottom + GAP }),
    }
    // What it holds can change while it is open, so this looks each time.
    setStyle(last => JSON.stringify(last) === JSON.stringify(next) ? last : next)
  })
  useEffect(() => {
    if (!open) return
    const inside = (part: HTMLElement | null, event: Event) => event.target instanceof Node && Boolean(part?.contains(event.target))
    const pressed = (event: Event) => { if (!inside(anchor.current, event)) close() }
    const scrolled = (event: Event) => { if (!inside(popup.current, event)) close() }
    document.addEventListener('pointerdown', pressed, true)
    addEventListener('scroll', scrolled, true)
    addEventListener('resize', close)
    addEventListener('blur', close)
    return () => {
      document.removeEventListener('pointerdown', pressed, true)
      removeEventListener('scroll', scrolled, true)
      removeEventListener('resize', close)
      removeEventListener('blur', close)
    }
  })
  return { anchor, popup, style: style ?? { visibility: 'hidden' } as const }
}

/** The entry that Home, End and the arrows lead to. */
function step(key: string, at: number, count: number) {
  switch (key) {
    case 'ArrowDown': return Math.min(at + 1, count - 1)
    case 'ArrowUp': return Math.max(at - 1, 0)
    case 'Home': return 0
    case 'End': return count - 1
    default: return null
  }
}

export interface Option<T> {
  value: T
  label: string
  /** What choosing it means. */
  note?: ReactNode
  /** Stands before the label. */
  picture?: ReactNode
}

interface SelectProps<T> {
  label: string
  value: T
  options: Option<T>[]
  onChange: (value: T) => void
  disabled?: boolean
  /** What stands there while `value` is none of the options. */
  placeholder?: string
  title?: string
  className?: string
  /** The label stands over the choice, and the whole tile opens it. */
  tile?: boolean
}

/** One of several values. The window's toolkit would open a menu of its own
 * look here, without room for pictures and explanations. */
export function Select<T extends string | number>({ label, value, options, onChange, disabled, placeholder = t('Choose…'), title, className, tile }: SelectProps<T>) {
  const id = useId()
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const typed = useRef({ text: '', time: 0 })
  const { anchor, popup, style } = usePopup(open, () => setOpen(false))
  const chosen = options.find(option => option.value === value)
  const show = () => {
    // WebKitGTK does not focus a button that is pressed with the mouse.
    anchor.current?.querySelector('button')?.focus()
    setAt(Math.max(0, options.findIndex(option => option.value === value)))
    setOpen(true)
  }
  const choose = (option: Option<T> | undefined) => {
    setOpen(false)
    if (option && option.value !== value) onChange(option.value)
  }
  useEffect(() => {
    const list = popup.current
    const entry = list?.children[at] as HTMLElement | undefined
    if (!open || !list || !entry) return
    if (entry.offsetTop < list.scrollTop) list.scrollTop = entry.offsetTop - EDGE
    else if (entry.offsetTop + entry.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = entry.offsetTop + entry.offsetHeight - list.clientHeight + EDGE
  }, [open, at, style.visibility])
  const press = (event: KeyboardEvent) => {
    if (event.ctrlKey || event.altKey || event.metaKey) return
    const next = step(event.key, at, options.length)
    if (next !== null || event.key === 'Enter' || event.key === ' ') {
      event.preventDefault()
      if (!open) show()
      else if (next !== null) setAt(next)
      else choose(options[at])
    } else if (event.key === 'Escape' && open) {
      // The dialog around it stays.
      event.preventDefault()
      event.stopPropagation()
      setOpen(false)
    } else if (event.key === 'Tab') setOpen(false)
    else if (event.key.length === 1) {
      const now = Date.now()
      const text = (now - typed.current.time < 700 ? typed.current.text : '') + event.key.toLowerCase()
      typed.current = { text, time: now }
      const found = options.findIndex(option => option.label.toLowerCase().startsWith(text))
      if (!open) show()
      if (found >= 0) setAt(found)
    }
  }
  return <div className={clsx('select', tile && 'tile', className)} ref={anchor}>
    <button type="button" role="combobox" aria-haspopup="listbox" aria-expanded={open} aria-controls={open ? id : undefined}
      aria-activedescendant={open ? `${id}-${at}` : undefined} aria-label={label} title={title} disabled={disabled}
      onClick={() => open ? setOpen(false) : show()} onKeyDown={press} onBlur={() => setOpen(false)}>
      {chosen?.picture}
      {tile && <small>{label}</small>}
      <strong>{chosen?.label ?? placeholder}</strong>
      <ChevronDown size={15} aria-hidden />
    </button>
    {/* The focus stays on the button, so a press here must not take it. */}
    {open && <div className="popup" role="listbox" id={id} aria-label={label} ref={popup} style={style} onPointerDown={event => event.preventDefault()} onMouseDown={event => event.preventDefault()}>
      {options.map((option, index) => <div key={option.value} id={`${id}-${index}`} role="option" className="entry" data-at={index === at || undefined}
        aria-selected={option.value === value} aria-label={option.label} aria-describedby={option.note ? `${id}-${index}-note` : undefined}
        onPointerMove={() => setAt(index)} onClick={() => choose(option)}>
        {option.picture}
        <div><strong>{option.label}</strong>{option.note && <p id={`${id}-${index}-note`}>{option.note}</p>}</div>
        {option.value === value && <Check size={16} aria-hidden />}
      </div>)}
    </div>}
  </div>
}

export interface Action {
  label: string
  /** For a screen reader, when the page has several such menus. */
  name?: string
  note?: ReactNode
  icon?: ReactNode
  danger?: boolean
  disabled?: boolean
  onSelect: () => void
}

/** What else can be done, behind one button. Without `children` the button
 * shows three dots. */
export function Menu({ label, actions, variant = 'quiet', size, disabled, className, children }: {
  label: string
  actions: (Action | false | null | undefined)[]
  variant?: 'secondary' | 'quiet' | 'glass'
  size?: 'sm' | 'icon'
  disabled?: boolean
  className?: string
  children?: ReactNode
}) {
  const id = useId()
  const [open, setOpen] = useState(false)
  const button = useRef<HTMLButtonElement>(null)
  const { anchor, popup, style } = usePopup(open, () => setOpen(false))
  const entries = () => [...popup.current?.querySelectorAll<HTMLElement>('[role=menuitem]:not(:disabled)') ?? []]
  const placed = open && !('visibility' in style)
  useEffect(() => { if (placed) entries()[0]?.focus() }, [placed])
  const leave = () => {
    setOpen(false)
    button.current?.focus()
  }
  const press = (event: KeyboardEvent) => {
    if (!open) {
      if (event.key === 'ArrowDown') { event.preventDefault(); setOpen(true) }
      return
    }
    const all = entries()
    const next = step(event.key, all.indexOf(document.activeElement as HTMLElement), all.length)
    if (next !== null) { event.preventDefault(); all[next]?.focus() }
    else if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); leave() }
    else if (event.key === 'Tab') leave()
  }
  const offered = actions.filter(action => Boolean(action)) as Action[]
  if (!offered.length) return null
  return <div className={clsx('menu', className)} ref={anchor} onKeyDown={press}>
    <button type="button" ref={button} className={clsx('btn', `btn-${variant}`, size ? `btn-${size}` : !children && 'btn-icon')} disabled={disabled}
      aria-haspopup="menu" aria-expanded={open} aria-label={label} title={children ? undefined : label} onClick={() => setOpen(!open)}>
      {children ? <>{children}<ChevronDown aria-hidden /></> : <Ellipsis aria-hidden />}
    </button>
    {open && <div className="popup" role="menu" aria-label={label} ref={popup} style={style}>
      {offered.map(({ label, name = label, note, icon, danger, disabled, onSelect }, index) => <button key={label} type="button" role="menuitem" className={clsx('entry', danger && 'entry-danger')}
        aria-label={name} aria-describedby={note ? `${id}-${index}` : undefined} disabled={disabled} onPointerMove={event => event.currentTarget.focus()} onClick={() => { leave(); onSelect() }}>
        {icon}<div><strong>{label}</strong>{note && <p id={`${id}-${index}`}>{note}</p>}</div>
      </button>)}
    </div>}
  </div>
}
