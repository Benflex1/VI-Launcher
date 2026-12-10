import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'
import { GraphicsPage } from './graphics'
import { makeSettings, runtime } from '@/test/fixtures'

function Harness({ dirty = true }: { dirty?: boolean }) {
  const [draft, setDraft] = useState(makeSettings())
  const [saved, setSaved] = useState(0)
  return <>
    <GraphicsPage runtime={runtime} running={false} draft={draft} change={setDraft}
      save={() => setSaved(value => value + 1)} dirty={dirty} pending={false} />
    <output data-testid="saved">{saved}</output>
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

  it('invokes Save only when changes are pending', async () => {
    const { rerender } = render(<Harness dirty={false} />)
    expect(screen.getByRole('button', { name: 'Save settings' })).toBeDisabled()
    rerender(<Harness dirty />)
    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }))
    expect(screen.getByTestId('saved')).toHaveTextContent('1')
  })

  it('shows an empty state without a runtime', () => {
    render(<GraphicsPage runtime={undefined} running={false} draft={undefined} change={vi.fn()} save={vi.fn()} dirty={false} pending={false} />)
    expect(screen.getByText('No runtime selected')).toBeInTheDocument()
  })
})
