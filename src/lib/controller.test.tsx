import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Menu, Select } from '@/components/ui/menu'
import { follow, nearest, type Box, type Press } from './controller'

const at = (left: number, top: number, width = 100, height = 40): Box => ({ left, top, right: left + width, bottom: top + height })

describe('nearest', () => {
  it('prefers what lies straight ahead to what is only nearer', () => {
    // A row of settings: the switch below this one, not the link beside it.
    expect(nearest(at(500, 0), [at(0, 50), at(500, 90)], 'down')).toBe(1)
    expect(nearest(at(500, 0), [at(0, 50), at(200, 60)], 'down')).toBe(1)
    expect(nearest(at(0, 0), [at(300, 200), at(900, 10)], 'right')).toBe(1)
  })
  it('stays in a row whose parts are not at the same height', () => {
    expect(nearest(at(0, 0, 100, 38), [at(120, 4, 100, 38)], 'down')).toBeNull()
    expect(nearest(at(0, 0, 100, 38), [at(120, 4, 100, 38)], 'right')).toBe(0)
  })
  it('goes back the same way in a grid', () => {
    const grid = [0, 1, 2, 3, 4, 5].map(index => at(index % 3 * 120, Math.floor(index / 3) * 60))
    expect(nearest(grid[1], grid, 'down')).toBe(4)
    expect(nearest(grid[4], grid, 'up')).toBe(1)
    expect(nearest(grid[4], grid, 'left')).toBe(3)
    expect(nearest(grid[5], grid, 'right')).toBeNull()
  })
})

/** jsdom lays nothing out, so every control says where it is. */
function Window({ onPress, dialog, go = 'Play' }: { onPress?: (name: string) => void; dialog?: boolean; go?: string | null }) {
  const button = (name: string, box: string, more: object = {}) => <button data-box={box} onClick={() => onPress?.(name)} {...more}>{name}</button>
  return <>
    <aside className="rail"><nav>
      {button('First', '0 60', { 'aria-current': 'page' })}{button('Second', '0 110')}
    </nav></aside>
    <main>
      <header className="bar">{button('Refresh', '600 10')}</header>
      <div className="page">
        {button('One', '300 100')}{button('Two', '300 200', { disabled: true })}{button('Three', '300 300')}
        {go && button(go, '300 400', { className: go === 'Play' ? 'go' : 'go go-stop' })}
      </div>
      {dialog && <dialog open data-box="0 0">{button('Cancel', '300 210')}{button('Delete', '420 210')}</dialog>}
    </main>
    <div className="window-controls">{button('Close', '900 10')}</div>
  </>
}

let following: ReturnType<typeof follow>
const pads = vi.fn()
beforeEach(() => {
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const [left, top] = (this.getAttribute('data-box') ?? '0 0').split(' ').map(Number)
    return { ...at(left, top), width: 100, height: 40, x: left, y: top, toJSON: () => '' }
  })
  following = follow(pads)
})
afterEach(() => {
  following.stop()
  vi.restoreAllMocks()
  pads.mockClear()
})
const press = (...all: Press[]) => act(async () => { for (const press of all) following.signal({ press, held: false, pad: 'xbox' }) })

describe('a controller on a page', () => {
  it('first shows where one is, then moves and presses', async () => {
    const pressed = vi.fn()
    render(<Window onPress={pressed} />)
    await press('accept')
    expect(screen.getByRole('button', { name: 'Play' })).toHaveFocus()
    expect(pressed).not.toHaveBeenCalled()
    // Two cannot be pressed.
    await press('up', 'up')
    expect(screen.getByRole('button', { name: 'One' })).toHaveFocus()
    await press('accept')
    expect(pressed).toHaveBeenCalledExactlyOnceWith('One')
  })
  it('leaves the page only at its edge and comes back to the same place', async () => {
    render(<Window />)
    await press('down', 'up')
    expect(screen.getByRole('button', { name: 'Three' })).toHaveFocus()
    await press('left')
    expect(screen.getByRole('button', { name: 'First' })).toHaveFocus()
    await press('down', 'right')
    expect(screen.getByRole('button', { name: 'Three' })).toHaveFocus()
    await press('up', 'up', 'right')
    expect(screen.getByRole('button', { name: 'Close' })).toHaveFocus()
    await press('left')
    expect(screen.getByRole('button', { name: 'Refresh' })).toHaveFocus()
    await press('back')
    expect(screen.getByRole('button', { name: 'First' })).toHaveFocus()
  })
  it('goes from a list to the details beside it and back to what they are about', async () => {
    const button = (name: string, box: string, more: object = {}) => <button data-box={box} {...more}>{name}</button>
    render(<main>
      <header className="bar">{button('Refresh', '600 10')}</header>
      <div className="list">{button('This', '0 60', { 'aria-current': true })}{button('That', '0 110')}</div>
      <div className="detail">{button('Use', '300 400')}{button('Update', '420 400')}</div>
    </main>)
    await press('down')
    expect(screen.getByRole('button', { name: 'This' })).toHaveFocus()
    await press('down', 'right')
    expect(screen.getByRole('button', { name: 'Use' })).toHaveFocus()
    await press('left')
    expect(screen.getByRole('button', { name: 'This' })).toHaveFocus()
  })
  it('goes through the pages with the shoulder buttons', async () => {
    const pressed = vi.fn()
    render(<Window onPress={pressed} />)
    await press('nextPage')
    expect(pressed).toHaveBeenLastCalledWith('Second')
    expect(screen.getByRole('button', { name: 'Play' })).toHaveFocus()
  })
  it('stays in a question, and back closes it', async () => {
    const pressed = vi.fn()
    render(<Window dialog onPress={pressed} />)
    screen.getByRole('button', { name: 'Cancel' }).focus()
    await press('left', 'up', 'nextPage')
    expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus()
    await press('right')
    expect(screen.getByRole('button', { name: 'Delete' })).toHaveFocus()
    await press('back')
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(pressed).not.toHaveBeenCalled()
  })
  it('does not stop what was started when Play is pressed twice', async () => {
    const pressed = vi.fn()
    const { rerender } = render(<Window onPress={pressed} />)
    await press('play', 'accept')
    rerender(<Window onPress={pressed} go="Stop" />)
    await press('accept')
    expect(pressed.mock.calls).toEqual([['Play']])
    // Who moves away and comes back means it.
    await press('up', 'down', 'accept')
    expect(pressed).toHaveBeenLastCalledWith('Stop')
  })
  it('goes on beside a button that is gone', async () => {
    vi.useFakeTimers()
    try {
      const { rerender } = render(<Window />)
      await press('down')
      rerender(<Window go={null} />)
      await act(() => vi.advanceTimersByTimeAsync(500))
      expect(screen.getByRole('button', { name: 'Three' })).toHaveFocus()
    } finally {
      vi.useRealTimers()
    }
  })
  it('is out of the way as soon as the keyboard is used', async () => {
    render(<Window />)
    await press('down')
    expect(document.documentElement.dataset.pad).toBe('xbox')
    expect(pads).toHaveBeenLastCalledWith('xbox')
    await userEvent.setup().keyboard('{Tab}')
    expect(document.documentElement.dataset.pad).toBeUndefined()
    expect(pads).toHaveBeenLastCalledWith(null)
  })
})

describe('a controller in a list that a button opened', () => {
  it('chooses a value, or leaves it as it was', async () => {
    const choose = vi.fn()
    render(<main><Select label="Proton" value="a" onChange={choose} options={[{ value: 'a', label: 'First' }, { value: 'b', label: 'Second' }]} /></main>)
    await press('down', 'accept')
    expect(screen.getByRole('listbox')).toBeInTheDocument()
    await press('back')
    expect(screen.queryByRole('listbox')).toBeNull()
    expect(choose).not.toHaveBeenCalled()
    await press('accept')
    await press('down')
    await press('accept')
    expect(choose).toHaveBeenCalledExactlyOnceWith('b')
  })
  it('does one of several things', async () => {
    const remove = vi.fn()
    render(<main><Menu label="More" actions={[{ label: 'Rename', onSelect: () => undefined }, { label: 'Remove', onSelect: remove }]} /></main>)
    await press('down')
    await press('accept')
    await press('down')
    await press('accept')
    expect(remove).toHaveBeenCalledOnce()
    expect(screen.getByRole('button', { name: 'More' })).toHaveFocus()
  })
  it('leaves the pointer alone while the page moves under it', async () => {
    render(<Window />)
    const user = userEvent.setup()
    await press('down')
    await user.pointer({ target: document.body, coords: { x: 5, y: 5, screenX: 5, screenY: 5 } })
    await user.pointer({ target: document.body, coords: { x: 5, y: 5, screenX: 5, screenY: 5 } })
    expect(document.documentElement.dataset.pad).toBe('xbox')
    await user.pointer({ target: document.body, coords: { x: 9, y: 5, screenX: 9, screenY: 5 } })
    expect(document.documentElement.dataset.pad).toBeUndefined()
  })
})
