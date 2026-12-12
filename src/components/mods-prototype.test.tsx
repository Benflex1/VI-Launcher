import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import { ModsPrototypePage } from './mods-prototype'
import { mockAvailable, mockDisabled, mockVictory } from './mods-prototype-data'

describe('Mods page prototype (mocked)', () => {
  it('states that mods are unavailable and keeps vanilla play for reviewed runtimes today', () => {
    render(<ModsPrototypePage initial={mockDisabled} />)
    expect(screen.getByRole('status')).toHaveTextContent('LARP_NO_MODS=1')
    expect(screen.getByRole('button', { name: 'Vanilla' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByRole('button', { name: 'Default' })).toBeDisabled()
    expect(screen.getByRole('button', { name: /Import folder/ })).toBeDisabled()
    expect(screen.queryByRole('region', { name: 'Load order' })).not.toBeInTheDocument()
  })

  it('explains that a runtime without a loader has no mod support', () => {
    render(<ModsPrototypePage initial={mockVictory} />)
    expect(screen.getByRole('status')).toHaveTextContent('VIctory builds have no mod loader.')
    expect(screen.queryByRole('region', { name: 'Profile' })).not.toBeInTheDocument()
  })

  it('blocks modded play until conflicts are resolved and labels unknown compatibility', async () => {
    render(<ModsPrototypePage initial={mockAvailable} />)
    const issues = screen.getByRole('region', { name: 'Issues' })
    expect(within(issues).getByText('Action required')).toBeInTheDocument()
    expect(within(issues).getAllByText('Unknown')).toHaveLength(2)
    expect(screen.getByRole('button', { name: 'Default' })).toBeDisabled()
    await userEvent.selectOptions(within(issues).getByLabelText('Winner for shared-fonts.dat'), 'example-rival')
    expect(within(issues).getByText(/Example overlay and example-rival; example-rival is used/)).toBeInTheDocument()
    // The declared incompatibility, missing dependency and missing consent still block.
    expect(within(issues).getByText('Action required')).toBeInTheDocument()
  })

  it('asks for consent bound to the exact version before native code may run', async () => {
    render(<ModsPrototypePage initial={mockAvailable} />)
    await userEvent.click(screen.getByRole('button', { name: 'Review code' }))
    const dialog = screen.getByRole('dialog', { name: 'Allow native code' })
    expect(dialog).toHaveTextContent('c0ffee00c0ffee00')
    expect(dialog).toHaveTextContent('this exact version only')
    await userEvent.click(within(dialog).getByRole('button', { name: 'Allow this version' }))
    expect(screen.queryByRole('button', { name: 'Review code' })).not.toBeInTheDocument()
    expect(screen.queryByText(/has not allowed|you have not allowed/)).not.toBeInTheDocument()
  })

  it('shows the runtime-defined load order as read-only', () => {
    render(<ModsPrototypePage initial={mockAvailable} />)
    const order = screen.getByRole('region', { name: 'Load order' })
    const files = within(order).getAllByRole('listitem').map(item => item.querySelector('.mono')?.textContent)
    expect(files).toEqual(['ExampleCore.dll', 'example-overlay.asi', 'example-rival.asi'])
    expect(within(order).queryByRole('button')).not.toBeInTheDocument()
  })
})
