import { useEffect, useState } from 'react'
import { api } from './api'

/** The pages, used with a controller. The back end reads it (controller.rs) and
 * says what was pressed; where that leads is decided here. */

export type Direction = 'up' | 'down' | 'left' | 'right'
export type Press = Direction | 'accept' | 'back' | 'previousPage' | 'nextPage' | 'play'
/** Whose names the buttons have. */
export type Pad = 'xbox' | 'playstation' | 'nintendo'
export type Signal =
  /** `held`: it was not pressed again but is still held. */
  | { press: Press; held: boolean; pad: Pad }
  /** How far the right stick is down, from -1 to 1, until the next one. */
  | { scroll: number }

export interface Box { left: number; right: number; top: number; bottom: number }

/** A box as something that lies ahead: where it begins and ends on the way, and
 * from where to where it reaches across. */
function ahead({ left, right, top, bottom }: Box, to: Direction) {
  switch (to) {
    case 'down': return { near: top, far: bottom, from: left, until: right }
    case 'up': return { near: -bottom, far: -top, from: left, until: right }
    case 'right': return { near: left, far: right, from: top, until: bottom }
    case 'left': return { near: -right, far: -left, from: top, until: bottom }
  }
}

/** How far beside its own row something may be that left and right lead to. */
const BESIDE = 90

/** Which of the boxes comes next in a direction. What lies straight ahead counts
 * more than what is only nearer. */
export function nearest(from: Box, boxes: Box[], to: Direction): number | null {
  const start = ahead(from, to)
  const sideways = to === 'left' || to === 'right'
  interface Next { index: number; straight: boolean; gap: number; end: number; weight: number }
  let best: Next | null = null
  boxes.forEach((box, index) => {
    const { near, far, from: left, until: right } = ahead(box, to)
    // Two things in one row are often not at exactly the same height.
    if (far <= start.far || near < start.far - Math.min(far - near, start.far - start.near) / 2) return
    const gap = Math.max(0, near - start.far)
    const aside = Math.max(left - start.until, start.from - right)
    const straight = aside < -1
    if (sideways && aside > BESIDE) return
    const middles = (left + right - start.from - start.until) / 2
    // Left and right stay in the row, or go to the closest one.
    const weight = sideways && !straight ? gap ** 2 + 13 * aside ** 2 : 13 * gap ** 2 + middles ** 2
    const next = { index, straight, gap, end: Math.max(0, far - start.far), weight }
    const wins = (one: Next, other: Next) => one.straight && !other.straight && (sideways || one.gap < other.end)
    if (!best || wins(next, best) || (!wins(best, next) && next.weight < best.weight)) best = next
  })
  return (best as Next | null)?.index ?? null
}

const CONTROLS = 'button, a[href], input, summary, textarea, [tabindex="0"]'
/** What shows that it has the focus. */
const FOCUSED = `${CONTROLS}, .popup *`
const shown = (element: Element) => element.checkVisibility?.({ visibilityProperty: true }) ?? true
const usable = (element: Element) => !element.matches(':disabled') && shown(element) && !element.closest('.popup')
/** Everything in a part of the window that can have the focus. */
export const controls = (part: Element): HTMLElement[] => [...part.querySelectorAll<HTMLElement>(CONTROLS)].filter(usable)

const dialog = () => [...document.querySelectorAll<HTMLDialogElement>('dialog[open]')].at(-1)
/** The parts of the window. A direction leads out of one only at its edge. */
const zone = (element: Element) => element.closest('dialog[open], .rail, main, .window-controls')
const pages = () => [...document.querySelectorAll<HTMLElement>('.rail nav button')]
const page = () => pages().find(button => button.hasAttribute('aria-current'))

const scrolls = (element: Element) => element.scrollHeight > element.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(element).overflowY)
/** What scrolls an element, itself included. */
const scroller = (element: Element | null): Element | null => !element || scrolls(element) ? element : scroller(element.parentElement)
/** What a direction leads out of last: something that scrolls, a list, or the details beside it. */
const partOf = (element: Element | null): Element | null => !element || element.matches('.list, .detail') || scrolls(element) ? element : partOf(element.parentElement)
const canScroll = (element: Element, to: Direction) => to === 'up' ? element.scrollTop > 4
  : to === 'down' && element.scrollTop + element.clientHeight < element.scrollHeight - 4

/** What there is to see of an element inside of `part`, or nothing. */
function visible(element: Element, part: Element): Box | null {
  let { left, right, top, bottom } = element.getBoundingClientRect()
  for (let around = scroller(element.parentElement); around && around !== part && part.contains(around); around = scroller(around.parentElement)) {
    const frame = around.getBoundingClientRect()
    top = Math.max(top, frame.top)
    bottom = Math.min(bottom, frame.bottom)
    if (bottom - top < 8) return null
  }
  return { left, right, top, bottom }
}

/** Where a page begins: at Play, at what is chosen in a list, or at its first control. */
export function beginning(): HTMLElement | undefined {
  const main = document.querySelector('main')
  if (!main) return
  const all = controls(main)
  return all.find(element => element.matches('.go')) ?? all.find(element => element.matches('.list [aria-current]'))
    ?? all.find(element => !element.closest('.bar, .tabs')) ?? all[0]
}

export type Aim = { to: HTMLElement } | { scroll: Element; by: number } | null

/** Where a direction leads from an element. `last` had the focus on the page before. */
export function aim(active: Element, to: Direction, last?: HTMLElement | null): Aim {
  const own = zone(active)
  const start = (last?.isConnected && usable(last) ? last : undefined) ?? beginning()
  if (!own) return start ? { to: start } : null
  // The details of something can have the focus as a whole.
  const [inside] = active.matches(CONTROLS) ? [] : controls(active)
  if (inside) return { to: inside }

  const from = active.getBoundingClientRect()
  const vertical = to === 'up' || to === 'down'
  const beside = (parts: string) => {
    const all = [...document.querySelectorAll(parts)].flatMap(controls).filter(element => element !== active)
    const next = nearest(from, all.map(element => element.getBoundingClientRect()), to)
    return next === null ? undefined : all[next]
  }
  // The buttons of the window stand in one line with those of the page.
  const inLine = to === 'right' && active.closest('.bar') && beside('main .bar, .window-controls')
  if (inLine) return { to: inLine }
  for (let part = partOf(active); ; part = partOf(part.parentElement)) {
    if (!part || !own.contains(part)) part = own
    const view = part.getBoundingClientRect()
    // It was scrolled out of sight, and this is the way back to it.
    if (part !== active && vertical && scrolls(part) && (to === 'up' ? from.bottom <= view.top : from.top >= view.bottom)) return { to: active as HTMLElement }
    const found: { element: HTMLElement; box: Box }[] = []
    for (const element of controls(part)) {
      const box = element !== active && visible(element, part)
      if (box) found.push({ element, box })
    }
    const next = nearest(from, found.map(({ box }) => box), to)
    if (next !== null) {
      const { element, box } = found[next]
      const missing = to === 'down' ? box.bottom - view.bottom : view.top - box.top
      // There is something to read on the way.
      return vertical && missing > view.height * .7 && canScroll(part, to) ? { scroll: part, by: view.height * .6 } : { to: element }
    }
    if (vertical && canScroll(part, to)) return { scroll: part, by: view.height * .6 }
    const other = part.matches('.list') && to === 'right' ? '.detail' : part.matches('.detail') && to === 'left' ? '.list' : null
    const there = other ? [...own.querySelectorAll(other)].flatMap(controls) : []
    const over = there.find(element => element.matches('.list [aria-current]')) ?? (other && beside(other)) ?? there[0]
    if (over) return { to: over }
    if (part === own) break
  }

  let next: HTMLElement | undefined
  if (own.matches('main')) {
    if (to === 'left') next = page()
    else if (to === 'up') next = beside('.window-controls')
  } else if (own.matches('.rail')) {
    if (to === 'right') next = start
  } else if (own.matches('.window-controls') && to !== 'right') next = (to === 'left' ? beside('main .bar') : undefined) ?? (to === 'up' ? undefined : start)
  return next ? { to: next } : null
}

/** What was started stays started when A is pressed twice. */
const TWICE = 3000
/** Something that is only switched off while it is saved gets the focus back. */
const PATIENCE = 350

/** Follows what is pressed. `onPad` hears which controller is used, if any. */
export function follow(onPad: (pad: Pad | null) => void) {
  const root = document.documentElement
  let pad: Pad | null = null
  /** The last control on the page, and where the last one was. */
  let last: HTMLElement | null = null
  let place: { element: HTMLElement; section: Element | null; box: Box } | null = null
  let started = 0
  let waiting = 0
  const calm = () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches

  const focus = (element: HTMLElement, held = false) => {
    element.focus({ preventScroll: true })
    element.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: held || calm() ? 'instant' : 'smooth' })
  }
  const noticed = () => {
    const element = document.activeElement
    if (!(element instanceof HTMLElement) || element === document.body) return
    if (!element.matches(FOCUSED)) return look()
    place = { element, section: element.parentElement?.closest('.page > *, .detail > *') ?? null, box: element.getBoundingClientRect() }
    if (element.closest('main') && !element.closest('.popup, dialog')) last = element
  }
  const lost = () => {
    const element = document.activeElement
    return !element || !element.matches(FOCUSED) || element.matches(':disabled') || !shown(element)
  }
  /** What was pressed is gone or cannot be pressed: what is nearest to it has the focus then. */
  const recover = () => {
    clearTimeout(waiting)
    waiting = 0
    if (!pad || !lost()) return
    // The details of something can have the focus as a whole.
    const around = document.activeElement
    const [first] = around && around !== document.body && !around.matches(FOCUSED) ? controls(around) : []
    if (first) return focus(first)
    const before = place?.element
    if (before?.isConnected && usable(before) && (!dialog() || dialog()?.contains(before))) return focus(before)
    const part = dialog() ?? (before?.isConnected ? zone(before) : null) ?? document.querySelector('main')
    const all = part ? controls(part) : []
    // With all that was around it, there is something else to see now.
    const box = place?.section && !place.section.isConnected ? null : place?.box
    if (!box || !all.length) return void (all[0] && focus(dialog() ? all[0] : beginning() ?? all[0]))
    const away = (element: HTMLElement) => {
      const { left, right, top, bottom } = element.getBoundingClientRect()
      return Math.hypot(left + right - box.left - box.right, top + bottom - box.top - box.bottom)
    }
    focus(all.map(element => ({ element, away: away(element) })).reduce((a, b) => b.away < a.away ? b : a).element)
  }
  const look = () => { if (pad && !waiting && lost()) waiting = window.setTimeout(recover, PATIENCE) }
  const changes = new MutationObserver(look)

  /** Waits for what the page shows, which can take a moment. */
  let entering = 0
  const enter = (turn = 0) => {
    clearTimeout(entering)
    const element = beginning()
    const early = !element || element.closest('.bar, .tabs') || document.querySelector('.go:disabled')
    if (element && (turn > 8 || !early)) focus(element, true)
    else if (turn <= 8) entering = window.setTimeout(enter, 60, turn + 1)
  }
  const open = (button: HTMLElement, inside = !document.activeElement?.closest('.rail')) => {
    last = null
    button.click()
    if (!inside) return focus(button)
    place = null
    enter()
  }

  let typing = false
  const type = (key: string) => {
    typing = true
    document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
    typing = false
  }
  const accept = (element: Element) => {
    if (!(element instanceof HTMLElement)) return
    if (element.matches('.rail nav [aria-current]')) return enter()
    if (element.matches('.go-stop') && Date.now() - started < TWICE) return
    if (element.matches('.go:not(.go-stop)')) started = Date.now()
    element.click()
  }
  const back = (element: Element) => {
    const over = dialog()
    if (over) return over.close()
    const way = [...document.querySelectorAll<HTMLElement>('main :is(.back, .detail-back)')].find(usable)
    if (way) return way.click()
    const current = page()
    if (current && !element.closest('.rail')) focus(current)
  }
  const take = (press: Press, held: boolean) => {
    // A list that a button opened knows the keys.
    const list = document.querySelector('.popup')
    if (list) {
      switch (press) {
        case 'up': return type('ArrowUp')
        case 'down': return type('ArrowDown')
        case 'accept': return list.matches('[role=menu]') ? accept(document.activeElement ?? list) : type('Enter')
        case 'left': case 'right': return
        default: type('Escape')
      }
      if (press === 'back') return
    }
    const over = dialog()
    if (press === 'previousPage' || press === 'nextPage' || press === 'play') {
      const all = pages()
      const at = all.findIndex(button => button.hasAttribute('aria-current'))
      if (over || at < 0) return
      if (press === 'play') return at ? open(all[0], true) : enter()
      return open(all[(at + (press === 'nextPage' ? 1 : all.length - 1)) % all.length])
    }
    let element = document.activeElement
    if (lost()) {
      // A button that cannot be pressed for the moment is still a place to go on from.
      const before = place?.element
      const known = before?.isConnected && shown(before) && (!over || over.contains(before))
      if (!place && !over) return enter()
      if (press === 'accept' || press === 'back' || !known) {
        recover()
        // The first press only shows where one is, except to go back.
        if (press !== 'back' || lost()) return
        element = document.activeElement
      } else element = before!
    }
    if (!element) return
    if (press === 'accept') return accept(element)
    if (press === 'back') return back(element)
    const next = aim(element, press, last)
    started = 0
    if (!next) return
    if ('to' in next) focus(next.to, held)
    else next.scroll.scrollBy({ top: press === 'up' ? -next.by : next.by, behavior: held || calm() ? 'instant' : 'smooth' })
  }

  /** The right stick scrolls for as long as it is held. */
  let speed = 0
  let frame = 0
  const roll = (before: number, rest = 0) => {
    frame = requestAnimationFrame(now => {
      if (!speed) return
      const way = rest + speed * 1.5 * Math.min(now - before, 50)
      const whole = Math.trunc(way)
      const main = document.querySelector('main')
      const active = document.activeElement
      const target = document.querySelector('.popup') ?? scroller(active && active !== document.body ? active : null)
        ?? dialog() ?? (main && [main, ...main.querySelectorAll('*')].filter(scrolls).sort((a, b) => b.clientHeight - a.clientHeight)[0])
      if (whole) target?.scrollBy({ top: whole, behavior: 'instant' })
      roll(now, way - whole)
    })
  }
  const scroll = (by: number) => {
    const rests = !speed
    speed = by
    if (rests && by) roll(performance.now())
    if (!by) cancelAnimationFrame(frame)
  }

  const turnTo = (next: Pad) => {
    if (pad === next) return
    const first = !pad
    pad = next
    root.dataset.pad = next
    onPad(next)
    if (first) {
      noticed()
      changes.observe(document.body, { subtree: true, childList: true, attributeFilter: ['disabled', 'open'] })
    }
  }
  /** The mouse or the keyboard is used again. */
  const leave = () => {
    if (!pad) return
    pad = null
    delete root.dataset.pad
    changes.disconnect()
    clearTimeout(waiting)
    waiting = 0
    onPad(null)
  }
  let pointer = ''
  const moved = (event: PointerEvent) => {
    // The browser also tells of a pointer that rests while the page moves.
    const at = `${event.screenX},${event.screenY}`
    if (pointer && at !== pointer) leave()
    pointer = at
  }
  const other = () => { if (!typing) leave() }
  addEventListener('focusin', noticed)
  addEventListener('pointermove', moved, true)
  addEventListener('pointerdown', other, true)
  addEventListener('wheel', other, { capture: true, passive: true })
  addEventListener('keydown', other, true)
  return {
    signal: (signal: Signal) => {
      if ('scroll' in signal) return scroll(signal.scroll)
      clearTimeout(entering)
      turnTo(signal.pad)
      take(signal.press, signal.held)
    },
    stop: () => {
      leave()
      scroll(0)
      clearTimeout(entering)
      removeEventListener('focusin', noticed)
      removeEventListener('pointermove', moved, true)
      removeEventListener('pointerdown', other, true)
      removeEventListener('wheel', other, true)
      removeEventListener('keydown', other, true)
    },
  }
}

/** The controller that is being used, or `null` while it is something else. */
export function useController() {
  const [pad, setPad] = useState<Pad | null>(null)
  useEffect(() => {
    const following = follow(setPad)
    const end = api.onController(following.signal)
    return () => {
      end()
      following.stop()
    }
  }, [])
  return pad
}
