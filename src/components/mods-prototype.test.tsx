import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { ImportPreviewPanel, ModsPrototypePage } from './mods-prototype'
import { mockAvailable, mockDisabled, mockPreview, mockRejectedPreview, mockSubjects, mockVictory } from './mods-prototype-data'

describe('Mods page prototype (mocked)', () => {
  it('states that mods are unavailable and keeps vanilla play for reviewed runtimes today', () => {
    render(<ModsPrototypePage initial={mockDisabled} preview={mockPreview} />)
    expect(screen.getByRole('status')).toHaveTextContent('LARP_NO_MODS=1')
    expect(screen.getByRole('button', { name: 'Vanilla' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByRole('button', { name: 'Default' })).toBeDisabled()
    expect(screen.getByRole('button', { name: /Import folder/ })).toBeDisabled()
    expect(screen.queryByRole('region', { name: 'Load order' })).not.toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Recovery' })).not.toBeInTheDocument()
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
    // The declared incompatibility, missing dependency, case mismatch and missing consent still block.
    expect(within(issues).getByText('Action required')).toBeInTheDocument()
  })

  it('reports folders that differ only in letter case across mods', () => {
    render(<ModsPrototypePage initial={mockAvailable} />)
    const issues = screen.getByRole('region', { name: 'Issues' })
    expect(within(issues).getByText(/use the folders Fonts and fonts, which differ only in letter case/)).toBeInTheDocument()
  })

  it('asks for consent bound to the exact version and lists the code it covers', async () => {
    render(<ModsPrototypePage initial={mockAvailable} subjects={mockSubjects} />)
    await userEvent.click(screen.getByRole('button', { name: 'Review code: example-rival' }))
    const dialog = screen.getByRole('dialog', { name: 'Allow native code' })
    expect(dialog).toHaveTextContent('c0ffee00c0ffee00')
    expect(dialog).toHaveTextContent('this exact version and this installation only')
    expect(dialog).toHaveTextContent('no vi-mod.json')
    expect(within(dialog).getByRole('list', { name: 'Code files' })).toHaveTextContent('example-rival.asi')
    await userEvent.click(within(dialog).getByRole('button', { name: 'Allow this version' }))
    expect(screen.queryByRole('button', { name: 'Review code: example-rival' })).not.toBeInTheDocument()
  })

  it('asks again when a mod changed after consent and shows its declared details as unverified', async () => {
    render(<ModsPrototypePage initial={mockAvailable} subjects={mockSubjects} />)
    const again = screen.getByRole('button', { name: 'Changed · review again: Example overlay' })
    await userEvent.click(again)
    const dialog = screen.getByRole('dialog', { name: 'Allow native code' })
    expect(dialog).toHaveTextContent('Declared by the mod, not verified: Example overlay 1.2.0 by Example Author')
    expect(dialog).toHaveTextContent('declared details asks again')
  })

  it('keeps detached profiles and explains how to use them again', () => {
    render(<ModsPrototypePage initial={mockAvailable} />)
    expect(screen.getByText(/no longer found are kept unchanged \(2 profiles\)/)).toBeInTheDocument()
    expect(screen.getByText(/never deleted automatically/)).toBeInTheDocument()
  })

  it('shows the runtime-defined load order as read-only', () => {
    render(<ModsPrototypePage initial={mockAvailable} />)
    const order = screen.getByRole('region', { name: 'Load order' })
    const files = within(order).getAllByRole('listitem').map(item => item.querySelector('.mono')?.textContent)
    expect(files).toEqual(['ExampleCore.dll', 'example-overlay.asi', 'example-rival.asi'])
    expect(within(order).queryByRole('button')).not.toBeInTheDocument()
  })

  it('previews a folder before importing it into the library', async () => {
    render(<ModsPrototypePage initial={mockAvailable} preview={mockPreview} />)
    await userEvent.click(screen.getByRole('button', { name: /Import folder/ }))
    const panel = screen.getByRole('region', { name: 'Import preview' })
    expect(panel).toHaveTextContent('uses the folder example-lighting')
    expect(within(panel).getByRole('list', { name: 'Files' })).toHaveTextContent('example-lighting.asi')
    expect(panel).toHaveTextContent('Nothing is run')
    await userEvent.click(within(panel).getByRole('button', { name: 'Import to library' }))
    expect(screen.queryByRole('region', { name: 'Import preview' })).not.toBeInTheDocument()
    expect(screen.getByText('example-lighting-0-3 was added to the library.')).toBeInTheDocument()
  })
})

describe('Import preview', () => {
  it('refuses unsafe packages and explains every problem', () => {
    const onImport = vi.fn()
    render(<ImportPreviewPanel preview={mockRejectedPreview} onImport={onImport} onCancel={vi.fn()} />)
    const problems = screen.getByRole('list', { name: 'Import problems' })
    expect(problems).toHaveTextContent('setup.exe is an installer or script. VI Launcher never runs it.')
    expect(problems).toHaveTextContent('dxgi.dll would replace a module the runtime depends on.')
    expect(problems).toHaveTextContent('Data/ and data/ differ only in letter case.')
    expect(problems).toHaveTextContent('no .dll or .asi plugin')
    expect(screen.getByRole('button', { name: 'Import to library' })).toBeDisabled()
  })

  it('lets the user choose an id only without a manifest and validates it', async () => {
    const onImport = vi.fn()
    render(<ImportPreviewPanel preview={mockPreview} onImport={onImport} onCancel={vi.fn()} />)
    const id = screen.getByLabelText('Mod id')
    await userEvent.clear(id)
    await userEvent.type(id, 'bad id!')
    expect(screen.getByRole('alert')).toHaveTextContent('letters, digits')
    expect(screen.getByRole('button', { name: 'Import to library' })).toBeDisabled()
    await userEvent.clear(id)
    await userEvent.type(id, 'lighting')
    await userEvent.click(screen.getByRole('button', { name: 'Import to library' }))
    expect(onImport).toHaveBeenCalledWith('lighting')
  })

  it('keeps a declared id read-only, flags duplicates and explains updates', () => {
    render(<ImportPreviewPanel preview={{ ...mockPreview, idEditable: false, proposedId: 'declared', existing: 'declared', otherVersions: [] }} onImport={vi.fn()} onCancel={vi.fn()} />)
    expect(screen.getByLabelText('Mod id')).toHaveAttribute('readonly')
    expect(screen.getByText(/already in the library as declared/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Import to library' })).toBeDisabled()
  })

  it('warns that an update needs fresh consent', () => {
    render(<ImportPreviewPanel preview={{ ...mockPreview, otherVersions: ['f'.repeat(64)] }} onImport={vi.fn()} onCancel={vi.fn()} />)
    expect(screen.getByText(/new version of example-lighting-0-3.*consent is asked again/)).toBeInTheDocument()
  })
})
