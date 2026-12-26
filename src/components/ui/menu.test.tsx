import { fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'
import { Menu, Select } from './menu'

const cars = [
  { value: 'coupe', label: 'Coupe', note: 'Two doors.' },
  { value: 'saloon', label: 'Saloon' },
  { value: 'sports', label: 'Sports car' },
]

function Garage({ changed, disabled }: { changed: (value: string) => void; disabled?: boolean }) {
  const [value, setValue] = useState('saloon')
  return <><Select label="Car" value={value} options={cars} disabled={disabled} onChange={next => { setValue(next); changed(next) }} /><button type="button">Elsewhere</button></>
}

const car = () => screen.getByRole('combobox', { name: 'Car' })
/** The option the keyboard is on, as a screen reader hears it. */
const current = () => document.getElementById(car().getAttribute('aria-activedescendant') ?? '')?.getAttribute('aria-label')

describe('Select', () => {
  it('shows the choice, and what every option means', async () => {
    const changed = vi.fn()
    render(<Garage changed={changed} />)
    expect(car()).toHaveTextContent('Saloon')
    expect(car()).toHaveAttribute('aria-expanded', 'false')
    await userEvent.click(car())
    expect(car()).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByRole('option', { name: 'Coupe' })).toHaveAccessibleDescription('Two doors.')
    expect(screen.getByRole('option', { selected: true })).toHaveAccessibleName('Saloon')
    await userEvent.click(screen.getByRole('option', { name: 'Coupe' }))
    expect(changed).toHaveBeenCalledExactlyOnceWith('coupe')
    expect(car()).toHaveTextContent('Coupe')
    expect(screen.queryByRole('listbox')).toBeNull()
    expect(car()).toHaveFocus()
  })

  it('works with the keyboard alone', async () => {
    const changed = vi.fn()
    render(<Garage changed={changed} />)
    await userEvent.tab()
    await userEvent.keyboard('{ArrowDown}')
    expect(current()).toBe('Saloon')
    await userEvent.keyboard('{ArrowDown}{ArrowDown}{ArrowDown}')
    expect(current()).toBe('Sports car')
    await userEvent.keyboard('{Home}')
    expect(current()).toBe('Coupe')
    // Two letters tell the two with S apart.
    await userEvent.keyboard('sp')
    expect(current()).toBe('Sports car')
    expect(changed).not.toHaveBeenCalled()
    await userEvent.keyboard('{Enter}')
    expect(changed).toHaveBeenCalledExactlyOnceWith('sports')
    expect(car()).toHaveFocus()
  })

  it('leaves the choice alone on Escape, a press elsewhere, Tab and scrolling', async () => {
    const changed = vi.fn()
    render(<Garage changed={changed} />)
    for (const leave of [
      () => userEvent.keyboard('{Escape}'), () => userEvent.click(screen.getByText('Elsewhere')), () => userEvent.tab(),
      async () => { fireEvent.scroll(document) }, async () => { fireEvent.blur(window) },
    ]) {
      await userEvent.click(car())
      await userEvent.keyboard('{ArrowDown}')
      expect(screen.getByRole('listbox')).toBeInTheDocument()
      await leave()
      expect(screen.queryByRole('listbox')).toBeNull()
    }
    expect(changed).not.toHaveBeenCalled()
  })

  it('keeps Escape from the dialog around it only while it is open', async () => {
    const heard = vi.fn()
    render(<div onKeyDown={event => heard(event.key)}><Garage changed={vi.fn()} /></div>)
    await userEvent.click(car())
    await userEvent.keyboard('{Escape}')
    expect(heard).not.toHaveBeenCalled()
    await userEvent.keyboard('{Escape}')
    expect(heard).toHaveBeenCalledExactlyOnceWith('Escape')
  })

  it('cannot be opened while disabled', async () => {
    render(<Garage changed={vi.fn()} disabled />)
    await userEvent.click(car())
    expect(screen.queryByRole('listbox')).toBeNull()
  })
})

describe('Menu', () => {
  it('leads through its actions and gives the focus back', async () => {
    const remove = vi.fn()
    render(<Menu label="More about it" actions={[
      { label: 'Open folder', note: 'In your file manager.', onSelect: vi.fn() },
      false,
      { label: 'Update', disabled: true, onSelect: vi.fn() },
      { label: 'Delete', name: 'Delete it for good', danger: true, onSelect: remove },
    ]} />)
    const more = screen.getByRole('button', { name: 'More about it' })
    await userEvent.tab()
    await userEvent.keyboard('{Enter}')
    expect(screen.getByRole('menuitem', { name: 'Open folder' })).toHaveFocus()
    expect(screen.getByRole('menuitem', { name: 'Open folder' })).toHaveAccessibleDescription('In your file manager.')
    // What cannot be done now is passed over.
    await userEvent.keyboard('{ArrowDown}')
    expect(screen.getByRole('menuitem', { name: 'Delete it for good' })).toHaveFocus()
    await userEvent.keyboard('{Escape}')
    expect(screen.queryByRole('menu')).toBeNull()
    expect(more).toHaveFocus()
    expect(remove).not.toHaveBeenCalled()
    await userEvent.keyboard('{ArrowDown}{End}{Enter}')
    expect(remove).toHaveBeenCalledOnce()
    expect(more).toHaveFocus()
  })

  it('is not there without anything to do', () => {
    render(<Menu label="More about it" actions={[null, false, undefined]} />)
    expect(screen.queryByRole('button')).toBeNull()
  })
})
