import { useEffect, useLayoutEffect, useRef, useState, type ComponentType } from 'react'
import { MoreHorizontal } from 'lucide-react'

export interface NavItem {
  title: string
  icon: ComponentType<{ size?: number; strokeWidth?: number }>
}

/**
 * Measures the available navigation width and decides how many items render
 * inline. Items that no longer fit move into an overflow menu, so every page is
 * always reachable and the right-hand status/window cluster is never overlapped.
 *
 * Compactness is progressive: full labels -> icon-only inline -> overflow menu.
 * The decision is based on actual element widths (ResizeObserver), not only
 * viewport breakpoints, so desktop scaling and variable chrome are handled.
 */
export function useResponsiveNav<T extends NavItem>(items: readonly T[]) {
  const navRef = useRef<HTMLElement | null>(null)
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([])
  const [available, setAvailable] = useState<number | null>(null)
  const [compact, setCompact] = useState(false)
  const [visibleCount, setVisibleCount] = useState(items.length)

  useLayoutEffect(() => {
    const nav = navRef.current
    if (!nav) return
    const update = () => setAvailable(nav.clientWidth)
    update()
    const observer = new ResizeObserver(update)
    observer.observe(nav)
    return () => observer.disconnect()
  }, [])

  useEffect(() => {
    if (available == null) return
    const gap = 2
    // Buttons are measured in their current rendered state. offsetWidth is the
    // stable border-box width; when already compacted the icon width is used.
    const measure = (iconOnly: boolean) => {
      let total = 0
      itemRefs.current.forEach((el, i) => {
        if (!el) return
        total += iconOnly ? 46 : el.offsetWidth
        if (i < items.length - 1) total += gap
      })
      return total
    }

    // First try full labels. The nav is allowed to be at its natural content
    // width within the middle grid track.
    const allFull = measure(false)
    if (allFull <= available) {
      setCompact(false)
      setVisibleCount(items.length)
      return
    }

    // Not enough room for labels: icon-only keeps all seven pages inline.
    const allIcons = items.length * 46
    if (allIcons <= available) {
      setCompact(true)
      setVisibleCount(items.length)
      return
    }

    // Extreme narrow widths (below supported minimum): keep icon items that
    // fit and move the rest to an accessible overflow menu as a last resort.
    setCompact(true)
    const moreWidth = 46
    let used = moreWidth
    let count = 0
    for (let i = 0; i < items.length; i++) {
      const width = 46 + (i < items.length - 1 ? gap : 0)
      if (used + width > available) break
      used += width
      count++
    }
    setVisibleCount(Math.max(1, count))
  }, [available, items.length])

  return { navRef, itemRefs, compact, visibleCount }
}

export function OverflowMenu<T extends NavItem>({
  items,
  startIndex,
  current,
  onSelect,
}: {
  items: readonly T[]
  startIndex: number
  current: string
  onSelect: (title: T['title']) => void
}) {
  const [open, setOpen] = useState(false)
  const ref = useRef<HTMLDivElement | null>(null)
  const hidden = items.slice(startIndex)

  useEffect(() => {
    if (!open) return
    const close = (event: MouseEvent) => {
      if (ref.current && !ref.current.contains(event.target as Node)) setOpen(false)
    }
    const esc = (event: KeyboardEvent) => event.key === 'Escape' && setOpen(false)
    document.addEventListener('mousedown', close)
    document.addEventListener('keydown', esc)
    return () => {
      document.removeEventListener('mousedown', close)
      document.removeEventListener('keydown', esc)
    }
  }, [open])

  if (hidden.length === 0) return null
  const activeHidden = hidden.some(item => item.title === current)

  return (
    <div className="nav-overflow" ref={ref}>
      <button
        type="button"
        className={activeHidden ? 'nav-overflow-trigger active' : 'nav-overflow-trigger'}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label="More pages"
        title="More pages"
        onClick={() => setOpen(value => !value)}
      >
        <MoreHorizontal size={18} strokeWidth={1.9} />
      </button>
      {open && (
        <div className="nav-overflow-menu" role="menu" aria-label="More pages">
          {hidden.map(({ title, icon: Icon }) => (
            <button
              key={title}
              type="button"
              role="menuitem"
              className={title === current ? 'active' : ''}
              aria-current={title === current ? 'page' : undefined}
              onClick={() => {
                onSelect(title)
                setOpen(false)
              }}
            >
              <Icon size={16} strokeWidth={1.9} />
              <span>{title}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
