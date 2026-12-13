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

  it('lists an installed runtime\'s own options instead of its fixed mode', async () => {
    const installed = {
      ...runtime,
      modes: [{ id: 'default', output: 'Set in the game', internal: 'Set by the runtime', upscaler: 'Runtime default', quality: 'Runtime default', frameGeneration: 'Runtime default' }],
      presets: { Recommended: 'default' },
      options: [{ id: 'upscaler', label: 'Upscaler', description: 'What upscales the picture.', default: 'auto', values: { auto: 'Automatic', fsr: 'AMD FSR' }, advanced: false, requiresFrameGeneration: false }],
      optionGroups: [{ id: 'rendering', label: 'Rendering', options: ['upscaler'] }],
    }
    const change = vi.fn()
    render(<GraphicsPage runtime={installed} running={false} draft={makeSettings({ mode: 'default', options: {} })} change={change} pending={false} />)
    expect(screen.queryByText('Runtime default')).not.toBeInTheDocument()
    expect(screen.getAllByText('Upscaler')).toHaveLength(1)
    await userEvent.selectOptions(screen.getByLabelText('Upscaler'), 'fsr')
    expect(change).toHaveBeenCalledWith(expect.objectContaining({ preset: 'Custom', options: { upscaler: 'fsr' } }))
  })

  it('shows an empty state without a runtime', () => {
    render(<GraphicsPage runtime={undefined} running={false} draft={undefined} change={vi.fn()} pending={false} />)
    expect(screen.getByText('No runtime selected')).toBeInTheDocument()
  })
})
