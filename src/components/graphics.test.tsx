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

  it('says who every preset is for and what it gives up', () => {
    render(<Harness />)
    expect(screen.getByRole('button', { name: 'Recommended' })).toHaveAccessibleDescription(/^For most graphics cards/)
    expect(screen.getByRole('button', { name: 'Performance' })).toHaveAccessibleDescription(/Gives up the 2560 × 1440 picture/)
    expect(screen.queryByRole('button', { name: 'Custom' })).not.toBeInTheDocument()
  })

  it('names what was changed from which preset and resets it', async () => {
    render(<Harness />)
    expect(screen.queryByRole('button', { name: /Reset/ })).not.toBeInTheDocument()
    await userEvent.selectOptions(screen.getByLabelText('Display mode'), 'windowed')
    expect(screen.getByText('Changed from Recommended').parentElement).toHaveTextContent('Changed from Recommended Display mode')
    await userEvent.click(screen.getByRole('button', { name: 'Reset to Recommended' }))
    expect(screen.getByTestId('draft')).toHaveTextContent('"preset":"Recommended"')
    expect(screen.getByRole('button', { name: 'Recommended' })).toHaveAttribute('aria-pressed', 'true')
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

  it('lists an option\'s default first, such as leaving a setting to the game', () => {
    const installed = {
      ...runtime,
      options: [{ id: 'fps', label: 'Frame rate', description: 'Frames a second.', default: 'game', values: { '30': '30 FPS', '60': '60 FPS', game: 'Set in the game (F10)' }, advanced: false, requiresFrameGeneration: false }],
      optionGroups: [{ id: 'display', label: 'Display', options: ['fps'] }],
    }
    render(<GraphicsPage runtime={installed} running={false} draft={makeSettings({ options: {} })} change={vi.fn()} pending={false} />)
    const values = Array.from((screen.getByLabelText('Frame rate') as HTMLSelectElement).options).map(option => option.value)
    expect(values).toEqual(['game', '30', '60'])
  })

  it('adds and removes the user\'s own environment variables without leaving the preset', async () => {
    render(<Harness />)
    expect(screen.getByRole('button', { name: /Add/ })).toBeDisabled()
    await userEvent.type(screen.getByLabelText('Variable name'), '1BAD')
    expect(screen.getByRole('button', { name: /Add/ })).toBeDisabled()
    await userEvent.clear(screen.getByLabelText('Variable name'))
    await userEvent.type(screen.getByLabelText('Variable name'), 'DXVK_HUD')
    await userEvent.type(screen.getByLabelText('Variable value'), 'fps')
    await userEvent.click(screen.getByRole('button', { name: /Add/ }))
    expect(screen.getByTestId('draft')).toHaveTextContent('"env":{"DXVK_HUD":"fps"}')
    expect(screen.getByTestId('draft')).not.toHaveTextContent('"preset":"Custom"')
    expect(screen.getByText('Environment variables (1)')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Remove DXVK_HUD' }))
    expect(screen.getByTestId('draft')).toHaveTextContent('"env":{}')
  })

  it('shows an empty state without a runtime', () => {
    render(<GraphicsPage runtime={undefined} running={false} draft={undefined} change={vi.fn()} pending={false} />)
    expect(screen.getByText('No runtime selected')).toBeInTheDocument()
  })
})
