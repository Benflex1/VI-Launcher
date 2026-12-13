import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'
import { GraphicsPage } from './graphics'
import { makeSettings, runtime } from '@/test/fixtures'

function Harness() {
  const [draft, setDraft] = useState(makeSettings())
  return <>
    <GraphicsPage runtime={runtime} running={false} draft={draft} change={setDraft} pending={false} />
    <output data-testid="draft">{JSON.stringify(draft)}</output>
  </>
}

describe('Graphics settings', () => {
  it('updates the draft and marks custom changes', async () => {
    render(<Harness />)
    await userEvent.selectOptions(screen.getByLabelText('Display mode'), 'windowed')
    expect(screen.getByTestId('draft')).toHaveTextContent('"preset":"Custom"')
    expect(screen.getByTestId('draft')).toHaveTextContent('"display":"windowed"')
  })

  it('applies a named preset through the shared resolver', async () => {
    render(<Harness />)
    await userEvent.click(screen.getByRole('button', { name: 'Performance' }))
    expect(screen.getByRole('button', { name: 'Performance' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByTestId('draft')).toHaveTextContent('"mode":"1080p"')
  })

  it('has no Save button: every change is saved', () => {
    render(<Harness />)
    expect(screen.queryByRole('button', { name: /Save/ })).not.toBeInTheDocument()
    expect(screen.getByText(/changes are saved automatically/)).toBeInTheDocument()
  })

  it('shows an empty state without a runtime', () => {
    render(<GraphicsPage runtime={undefined} running={false} draft={undefined} change={vi.fn()} pending={false} />)
    expect(screen.getByText('No runtime selected')).toBeInTheDocument()
  })
})
