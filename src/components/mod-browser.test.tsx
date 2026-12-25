import { useState } from 'react'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { modsApi, type CatalogueCard, type CataloguePage, type CatalogueView, type ModsView, type Offer, type OfferStep } from '@/lib/mods'
import { still, useModInstalls } from './mod-browser'
import { ModsPage } from './mods'

const HERE = 'larpcity.1'
const card = (id: string, name: string, more: Partial<CatalogueCard> = {}): CatalogueCard => ({
  id, name, author: 'Halden', summary: `${name} in one sentence.`, kind: 'mod', categories: ['gameplay'], downloads: 10, version: '1.6', released: '2026-12-24', size: 2048, pictures: 0, ...more,
})
const cards = [card('storm', 'Storm Season', { downloads: 90, pictures: 2 }), card('radio', 'Dial In', { categories: ['music'], downloads: 1500 }), card('hook', 'Hookline', { categories: ['tools'] })]
const list = (more: Partial<CatalogueView> = {}): CatalogueView => ({ generated: '2026-12-24T18:00:00Z', mods: cards, unavailable: null, ...more })
const page = (id: string): CataloguePage => ({
  ...cards.find(card => card.id === id)!, description: 'Weather with a calendar.', howToUse: 'Press F7.', homepage: 'https://github.com/example/storm', license: 'MIT', hotkeys: ['F7'],
  requires: [{ id: 'hook', name: 'Hookline', min: null }], conflicts: [],
  versions: [{ version: '1.6', released: '2026-12-24', size: 2048, changelog: '- **Palms** bend' }, { version: '1.5', released: '2026-12-01', size: 1, changelog: 'First floods' }],
})
const step = (id: string, more: Partial<OfferStep> = {}): OfferStep => ({
  id, name: cards.find(card => card.id === id)!.name, author: 'Halden', homepage: '', license: 'MIT', version: '1.6', download: 2048, replaces: null, digest: null, asset: 'a', ...more,
})
const offer = (more: Partial<Offer> = {}): Offer => ({ installation: HERE, id: 'storm', name: 'Storm Season', identity: 'exactly-this', steps: [step('hook'), step('storm')], download: 4096, turnsOff: [], sharedHotkeys: [], ...more })

type Have = { id: string; version?: string; enabled?: boolean; needs?: string[] }
function view(have: Have[] = [], supported = true): ModsView {
  return {
    problem: null, detached: [], installation: HERE,
    installations: [{ installationId: HERE, runtimeId: 'larpcity', name: 'LarpCity', version: 'v1.9.0', root: '/srv/larp', active: true, supported, profiles: 1,
      availability: supported ? { state: 'available', contract: { adapterId: 'larpcity', release: 'v1.9.0', asiHosts: [], requiresConsent: true } } : { state: 'noLoader', reason: 'This build has no mod loader.' } }],
    library: have.map(({ id, version = '1.6', needs = [] }) => ({ id, name: cards.find(card => card.id === id)!.name, versions: [{
      digest: `d-${id}`, name: id, version, source: { kind: 'archive', name: `${id}.zip`, asset: 'a' }, importedAt: 0, totalBytes: 1, files: 1, plugins: [`${id}.asi`], dataFiles: 0,
      manifest: { schema: 1, id, name: id, version, authors: [], license: null, description: null, homepage: null, runtimes: [], requires: needs, conflicts: [] }, usedBy: [], deployed: false,
    }] })),
    profiles: { installationId: HERE, supported, selected: null, profiles: [{ id: 'default', name: 'Default', created: 0, updated: 0,
      mods: have.map(({ id, version = '1.6', enabled = true }) => ({ id, digest: `d-${id}`, enabled, name: cards.find(card => card.id === id)!.name, version, consent: 'granted', declaration: null, plugins: [`${id}.asi`], missing: false, newer: null, settings: [] })),
      plan: { issues: [], loadOrder: [], staged: 1, deployable: true }, deployment: null, deploymentProblem: null }] },
  }
}

/** The app holds the one install that can run. */
function Page({ running, withMods = true, show = true }: { running?: boolean; withMods?: boolean; show?: boolean }) {
  const [said, setSaid] = useState('')
  const installs = useModInstalls({ say: setSaid, onInstalled: async () => withMods })
  return <>{show && <ModsPage pending={false} running={Boolean(running)} installs={installs} run={async action => action()} say={setSaid} />}<p role="log">{said}</p></>
}
const names = () => within(screen.getByRole('list')).getAllByRole('button').map(button => button.querySelector('strong')?.textContent)
const open = async (name: string) => userEvent.click(await screen.findByRole('button', { name: new RegExp(`^${name}`) }))

beforeEach(() => {
  vi.restoreAllMocks()
  vi.spyOn(modsApi, 'state').mockResolvedValue(view())
  vi.spyOn(modsApi, 'catalogue').mockResolvedValue(list())
  vi.spyOn(modsApi, 'refreshCatalogue').mockResolvedValue(false)
  vi.spyOn(modsApi, 'catalogueEntry').mockImplementation(async id => page(id))
  vi.spyOn(modsApi, 'offer').mockResolvedValue(offer())
  vi.spyOn(modsApi, 'picture').mockImplementation(async (id, index, size) => `data:image/jpeg;base64,${id}${index}${size}`)
  vi.spyOn(api, 'installProgress').mockResolvedValue(null)
})

describe('Browsing', () => {
  it('opens at once when nothing is installed, and fetches a newer list behind it', async () => {
    const newer = [...cards, card('late', 'Late Night')]
    vi.mocked(modsApi.catalogue).mockResolvedValueOnce(list()).mockResolvedValue(list({ mods: newer }))
    vi.mocked(modsApi.refreshCatalogue).mockResolvedValue(true)
    render(<Page />)
    expect(await screen.findByRole('button', { name: /^Storm Season/ })).toBeInTheDocument()
    expect(await screen.findByRole('button', { name: /^Late Night/ })).toBeInTheDocument()
    expect(modsApi.catalogue).toHaveBeenCalledWith(HERE)
  })

  it('shows installed mods first when there are some, and asks for no newer list then', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'radio' }]))
    render(<Page />)
    expect(await screen.findByRole('button', { name: 'Installed, 1' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByLabelText('Enable Dial In')).toBeChecked()
    expect(modsApi.refreshCatalogue).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Browse' }))
    await waitFor(() => expect(modsApi.refreshCatalogue).toHaveBeenCalledOnce())
  })

  it('narrows, sorts and says when nothing matches', async () => {
    render(<Page />)
    await screen.findByRole('button', { name: /^Dial In/ })
    expect(names()).toEqual(['Dial In', 'Storm Season', 'Hookline'])
    await userEvent.selectOptions(screen.getByRole('combobox', { name: 'Sort by' }), 'Name')
    expect(names()).toEqual(['Dial In', 'Hookline', 'Storm Season'])
    await userEvent.click(screen.getByRole('button', { name: 'Music' }))
    expect(names()).toEqual(['Dial In'])
    await userEvent.type(screen.getByRole('searchbox', { name: 'Search mods' }), 'storm')
    expect(screen.getByText('No mod matches')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Show all mods' }))
    expect(names()).toHaveLength(3)
  })

  it('marks what Play has', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'storm' }, { id: 'radio', version: '1.0' }, { id: 'hook', enabled: false }]))
    render(<Page />)
    await userEvent.click(await screen.findByRole('button', { name: 'Browse' }))
    expect(await screen.findByRole('button', { name: /^Storm Season/ })).toHaveTextContent('Installed')
    expect(screen.getByRole('button', { name: /^Dial In/ })).toHaveTextContent('Update')
    expect(screen.getByRole('button', { name: /^Hookline/ })).toHaveTextContent('Installed, off')
  })

  it('keeps the filter and the place when a mod was looked at', async () => {
    render(<Page />)
    await userEvent.type(await screen.findByRole('searchbox', { name: 'Search mods' }), 'storm')
    await open('Storm Season')
    await userEvent.click(await screen.findByRole('button', { name: 'Back to all mods' }))
    expect(screen.getByRole('searchbox', { name: 'Search mods' })).toHaveValue('storm')
    expect(screen.getByRole('button', { name: /^Storm Season/ })).toHaveFocus()
  })

  it('fetches nothing for a runtime without a list, and says why', async () => {
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ generated: null, mods: [], unavailable: 'There is no signed list of mods for native Linux runtimes.' }))
    render(<Page />)
    expect(await screen.findByText(/no signed list of mods for native/)).toBeInTheDocument()
    expect(modsApi.refreshCatalogue).not.toHaveBeenCalled()
  })

  it('offers another try when there is no list yet, and keeps an old one', async () => {
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ generated: null, mods: [] }))
    vi.mocked(modsApi.refreshCatalogue).mockRejectedValueOnce('GitHub could not be reached.')
    render(<Page />)
    expect(await screen.findByText(/GitHub could not be reached/)).toBeInTheDocument()
    vi.mocked(modsApi.catalogue).mockResolvedValue(list())
    vi.mocked(modsApi.refreshCatalogue).mockRejectedValueOnce('GitHub could not be reached.')
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByRole('button', { name: /^Storm Season/ })).toBeInTheDocument()
    expect(await screen.findByText(/There may be newer mods: GitHub could not be reached/)).toBeInTheDocument()
  })

  it('shows a still life for a mod without a picture, or when the picture cannot be read', async () => {
    vi.mocked(modsApi.picture).mockRejectedValue('gone')
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ mods: [cards[1], card('gone', 'Broken Link', { pictures: 1 })] }))
    render(<Page />)
    const picture = async (name: string) => (await screen.findByRole('button', { name: new RegExp(`^${name}`) })).querySelector('.picture img')
    expect(await picture('Dial In')).toHaveAttribute('src', '/kinds/music.webp')
    await waitFor(async () => expect(await picture('Broken Link')).toHaveAttribute('src', '/kinds/gameplay.webp'))
    expect(modsApi.picture).toHaveBeenCalledOnce()
    expect([still(['trainers']), still(['unheard-of', 'tools']), still([])]).toEqual(['/kinds/menus.webp', '/kinds/tools.webp', '/kinds/gameplay.webp'])
  })
})

describe('A mod\'s page', () => {
  it('says everything an install does before the button is pressed', async () => {
    vi.mocked(modsApi.offer).mockResolvedValue(offer({
      steps: [step('hook', { replaces: { version: '1.0', listed: true } }), step('radio', { download: 0, digest: 'd' }), step('storm', { replaces: { version: '0.9', listed: false } })],
      turnsOff: [{ id: 'sun', name: 'Always Sunny' }], sharedHotkeys: [{ key: 'F7', with: 'CineCam' }],
    }))
    render(<Page />)
    await open('Storm Season')
    const what = await screen.findByRole('list', { name: 'What this does' })
    expect(within(what).getAllByRole('listitem').map(item => item.textContent)).toEqual([
      'Downloads 4.0 KiB in all', 'Replaces your own copy of Storm Season 0.9 with 1.6', 'Updates Hookline 1.0 with 1.6', 'Also turns on Dial In 1.6',
      'Turns off Always Sunny, which does not work with it', 'F7 is used by CineCam too',
    ])
    expect(screen.getByText(/runs inside the game's sandbox.*VI Launcher does not check the code/)).toHaveTextContent('only if you trust Halden')
    expect(screen.getByText('Palms bend')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'github.com/example/storm' })).toBeInTheDocument()
  })

  it('names no sandbox on a runtime that loads mods itself, because there is none', async () => {
    const own = view()
    own.installations[0].availability = { state: 'available', contract: { adapterId: 'larpcity', release: 'v1.9.0', asiHosts: [], requiresConsent: true, mechanism: 'runtime-declared' } }
    vi.mocked(modsApi.state).mockResolvedValue(own)
    render(<Page />)
    await open('Storm Season')
    expect(await screen.findByText(/runs with your user's permissions and can read and change your files/)).toBeInTheDocument()
    expect(screen.queryByText(/sandbox/)).toBeNull()
  })

  it('installs exactly the offer in one click, without another question', async () => {
    const accept = vi.spyOn(modsApi, 'acceptOffer').mockImplementation(async () => {
      vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'hook' }, { id: 'storm' }]))
      return { name: 'Storm Season', profile: 'Default', enabled: true, issues: [] }
    })
    render(<Page />)
    await open('Storm Season')
    await userEvent.click(await screen.findByRole('button', { name: 'Install' }))
    expect(accept).toHaveBeenCalledExactlyOnceWith(offer())
    expect(await screen.findByText('Storm Season is installed. The next Play loads it.')).toBeInTheDocument()
    expect(await screen.findByText(/^Installed\. Version 1\.6/)).toBeInTheDocument()
    expect(screen.queryByRole('dialog')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Show installed mods' }))
    expect(screen.getByLabelText('Enable Storm Season')).toBeChecked()
  })

  it('goes on while another page is open, and can be cancelled from the list of mods', async () => {
    let fail = (_: string) => {}
    vi.spyOn(modsApi, 'acceptOffer').mockReturnValue(new Promise((_, reject) => { fail = reject }))
    const cancel = vi.spyOn(api, 'cancelRuntimeInstall').mockImplementation(async () => { fail('Cancelled. Nothing was installed.') })
    const { rerender } = render(<Page />)
    await open('Storm Season')
    await userEvent.click(await screen.findByRole('button', { name: 'Install' }))
    expect(await screen.findByRole('progressbar', { name: 'Install progress' })).toBeInTheDocument()
    rerender(<Page show={false} />)
    rerender(<Page />)
    expect(await screen.findByRole('button', { name: /^Storm Season/ })).toHaveTextContent('Installing…')
    await userEvent.click(screen.getByRole('button', { name: /^Installed/ }))
    await userEvent.click(within(screen.getByRole('group', { name: 'Installing Storm Season' })).getByRole('button', { name: 'Cancel the install' }))
    expect(cancel).toHaveBeenCalledOnce()
    expect(await screen.findByText('Cancelled. Nothing was installed.')).toBeInTheDocument()
    expect(screen.queryByRole('group', { name: 'Installing Storm Season' })).toBeNull()
  })

  it('says when Play would not load it, and why a mod stays off', async () => {
    vi.spyOn(modsApi, 'acceptOffer').mockResolvedValueOnce({ name: 'Storm Season', profile: 'Default', enabled: true, issues: [] })
      .mockResolvedValueOnce({ name: 'Storm Season', profile: 'Default', enabled: false, issues: [{ kind: 'declaredIncompatibility', id: 'storm', with: 'hook', blocking: true }] })
    render(<Page withMods={false} />)
    await open('Storm Season')
    await userEvent.click(await screen.findByRole('button', { name: 'Install' }))
    expect(await screen.findByText(/Play starts without mods; switch them on there/)).toBeInTheDocument()
    await userEvent.click(await screen.findByRole('button', { name: 'Install' }))
    expect(await screen.findByText('Storm Season is installed but stays off. Storm Season and Hookline declare that they are incompatible.')).toBeInTheDocument()
  })

  it('names the reason when it cannot be installed, and waits while the game runs', async () => {
    vi.mocked(modsApi.offer).mockRejectedValueOnce('It does not work with Always Sunny, which Beach Days needs.')
    const { unmount } = render(<Page />)
    await open('Storm Season')
    expect(await screen.findByText(/which Beach Days needs/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Install' })).toBeDisabled()
    unmount()
    render(<Page running />)
    await open('Storm Season')
    expect(await screen.findByText('Mods cannot change while the game runs.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Install' })).toBeDisabled()
  })

  it('offers the update of an older version and turns on one that is off', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'storm', version: '1.5' }, { id: 'hook', enabled: false }]))
    vi.mocked(modsApi.offer).mockImplementation(async (_, id) => id === 'storm'
      ? offer({ steps: [step('storm', { replaces: { version: '1.5', listed: true } })] }) : offer({ id: 'hook', name: 'Hookline', download: 0, steps: [step('hook', { download: 0, digest: 'd' })] }))
    render(<Page />)
    await userEvent.click(await screen.findByRole('button', { name: 'Storm Season 1.5' }))
    expect(await screen.findByRole('button', { name: 'Update to 1.6' })).toBeEnabled()
    await userEvent.click(screen.getByRole('button', { name: 'Back to your mods' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Hookline 1.6' }))
    expect(await screen.findByRole('button', { name: 'Turn on' })).toBeEnabled()
  })

  it('shows the pictures one at a time, larger', async () => {
    render(<Page />)
    await open('Storm Season')
    expect(await screen.findByRole('img', { name: 'Storm Season, picture 1 of 2' })).toHaveAttribute('src', 'data:image/jpeg;base64,storm0large')
    await userEvent.click(screen.getByRole('button', { name: 'Picture 2' }))
    expect(await screen.findByRole('img', { name: 'Storm Season, picture 2 of 2' })).toHaveAttribute('src', 'data:image/jpeg;base64,storm1large')
  })
})

describe('Removing a mod', () => {
  it('offers to remove what only this mod needed', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'storm', needs: ['hook'] }, { id: 'hook' }]))
    const edit = vi.spyOn(modsApi, 'edit').mockResolvedValue(undefined)
    render(<Page />)
    await userEvent.click(await screen.findByRole('button', { name: 'Remove Storm Season' }))
    const question = await screen.findByRole('group', { name: 'Not needed any more' })
    expect(question).toHaveTextContent('Nothing else needs Hookline')
    await userEvent.click(within(question).getByRole('button', { name: 'Remove it too' }))
    expect(edit.mock.calls.map(([, change]) => change)).toEqual([
      { action: 'removeMod', profile: 'default', modId: 'storm' }, { action: 'removeMod', profile: 'default', modId: 'hook' },
    ])
    expect(screen.queryByRole('group', { name: 'Not needed any more' })).toBeNull()
  })

  it('asks nothing when another mod needs it', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'storm', needs: ['hook'] }, { id: 'radio', needs: ['hook'] }, { id: 'hook' }]))
    const edit = vi.spyOn(modsApi, 'edit').mockResolvedValue(undefined)
    render(<Page />)
    await userEvent.click(await screen.findByRole('button', { name: 'Remove Storm Season' }))
    await waitFor(() => expect(edit).toHaveBeenCalledOnce())
    expect(screen.queryByRole('group', { name: 'Not needed any more' })).toBeNull()
  })
})
