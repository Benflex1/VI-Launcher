import { ChevronLeft } from 'lucide-react'
import { useEffect, useRef, type KeyboardEvent, type ReactNode } from 'react'
import { Button } from './ui/button'

/**
 * A list with the details of one entry beside it. In a small window the
 * details take the place of the list once the user chose an entry, with a way
 * back to it.
 */
export function ListDetail({ label, items, shown, chosen, open, detail, children }: {
  label: string
  items: { id: string; content: ReactNode }[]
  /** The entry whose details are there. */
  shown: string | null
  /** The user chose it; otherwise it is only the first thing to show. */
  chosen: boolean
  /** Shows an entry. `null` leads back to the list. */
  open: (id: string | null) => void
  /** Names the details. */
  detail: string
  children: ReactNode
}) {
  const list = useRef<HTMLDivElement>(null)
  const details = useRef<HTMLElement>(null)
  const was = useRef(chosen)
  // In a small window, the part that goes away had the focus.
  useEffect(() => {
    if (was.current === chosen) return
    was.current = chosen
    if (!chosen) list.current?.querySelector<HTMLElement>('[aria-current]')?.focus()
    else if (!list.current?.offsetWidth) details.current?.focus()
  }, [chosen])
  const step = (event: KeyboardEvent) => {
    const by = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    const entries = [...list.current?.querySelectorAll<HTMLElement>('.item') ?? []]
    const at = entries.indexOf(event.target as HTMLElement)
    if (!by || at < 0) return
    event.preventDefault()
    entries[at + by]?.focus()
  }
  return <div className="split" data-open={chosen || undefined}>
    <div className="list" ref={list} role="group" aria-label={label} onKeyDown={step}>
      {items.map(({ id, content }) => <button key={id} type="button" className="item" aria-current={shown === id || undefined}
        onClick={() => open(id)}>{content}</button>)}
    </div>
    <section className="detail" key={shown} ref={details} tabIndex={-1} aria-label={detail}>
      <Button className="detail-back" variant="quiet" onClick={() => open(null)}><ChevronLeft /> {label}</Button>
      {children}
    </section>
  </div>
}
