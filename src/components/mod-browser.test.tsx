import { useState } from 'react'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { modsApi, type CatalogueCard, type CataloguePage, type CatalogueView, type ModsView, type Offer, type OfferStep, type Update } from '@/lib/mods'
import { useModInstalls } from './mod-browser'
import { ModsPage } from './mods'
import { choose, optionsOf } from '@/test/menus'

const HERE = 'larpcity.1'
const card = (id: string, name: string, more: Partial<CatalogueCard> = {}): CatalogueCard => ({
  id, name, author: 'Halden', summary: `${name} in one sentence.`, kind: 'mod', categories: ['gameplay'], downloads: 10, version: '1.6', released: '2026-12-24', size: 2048, list: 'windows', pictures: 0, icon: null, ...more,
})
const cards = [card('storm', 'Storm Season', { downloads: 90, pictures: 2 }), card('radio', 'Dial In', { categories: ['music'], downloads: 1500 }), card('hook', 'Hookline', { categories: ['tools'] })]
const list = (more: Partial<CatalogueView> = {}): CatalogueView => ({ list: 'windows', generated: '2026-12-24T18:00:00Z', mods: cards, unavailable: null, ...more })
const page = (id: string): CataloguePage => ({
  ...cards.find(card => card.id === id)!, description: 'Weather with a calendar.', howToUse: 'Press F7.', homepage: 'https://github.com/example/storm', license: 'MIT', hotkeys: ['F7'],
  requires: [{ id: 'hook', name: 'Hookline', min: null }], conflicts: [],
  versions: [{ version: '1.6', released: '2026-12-24', size: 2048, changelog: '- **Palms** bend' }, { version: '1.5', released: '2026-12-01', size: 1, changelog: 'First floods' }],
  controls: '', code: null, upstream: null, viseScript: false,
})
const step = (id: string, more: Partial<OfferStep> = {}): OfferStep => ({
  id, name: cards.find(card => card.id === id)!.name, author: 'Halden', homepage: '', license: 'MIT', version: '1.6', download: 2048, built: false, replaces: null, digest: null, asset: 'a', ...more,
})
const offer = (more: Partial<Offer> = {}): Offer => ({ installation: HERE, id: 'storm', name: 'Storm Season', identity: 'exactly-this', steps: [step('hook'), step('storm')], download: 4096, turnsOff: [], sharedHotkeys: [], missing: null, ...more })

type Have = { id: string; version?: string; enabled?: boolean; needs?: string[]; previous?: string; locked?: boolean }
function view(have: Have[] = [], supported = true): ModsView {
  return {
    problem: null, detached: [], installation: HERE,
    installations: [{ installationId: HERE, runtimeId: 'larpcity', name: 'LarpCity', version: 'v1.9.0', root: '/srv/larp', active: true, supported, profiles: 1,
      availability: supported ? { state: 'available', contract: { adapterId: 'larpcity', release: 'v1.9.0', asiHosts: [], requiresConsent: true } } : { state: 'noLoader', reason: 'This build has no mod loader.' } }],
    library: have.map(({ id, version = '1.6', needs = [] }) => ({ id, name: cards.find(card => card.id === id)!.name, versions: [{
      digest: `d-${id}`, name: id, version, source: { kind: 'archive', name: `${id}.zip`, asset: 'a' }, importedAt: 0, totalBytes: 1, files: 1, plugins: [`${id}.asi`], dataFiles: 0,
      manifest: { schema: 1, id, name: id, version, authors: [], license: null, description: null, homepage: null, runtimes: [], requires: needs, conflicts: [] }, usedBy: [],
    }] })),
    profiles: { installationId: HERE, supported, selected: null, profiles: [{ id: 'default', name: 'Default', created: 0, updated: 0,
      mods: have.map(({ id, version = '1.6', enabled = true, previous, locked = false }) => ({ id, digest: `d-${id}`, enabled, name: cards.find(card => card.id === id)!.name, version, consent: 'granted', declaration: null, plugins: [`${id}.asi`], missing: false, newer: null, settings: [], previous: previous ? { version: previous } : null, locked })),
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
  vi.spyOn(modsApi, 'refreshPictures').mockResolvedValue(false)
  vi.spyOn(modsApi, 'catalogueEntry').mockImplementation(async (_, id) => page(id))
  vi.spyOn(modsApi, 'offer').mockResolvedValue(offer())
  vi.spyOn(modsApi, 'updates').mockResolvedValue([])
  vi.spyOn(modsApi, 'picture').mockImplementation(async (_, id, index, size) => `data:image/jpeg;base64,${id}${index}${size}`)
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

  it('shows installed mods first when there are some, and looks for updates only for those from the list', async () => {
    const own = view([{ id: 'radio' }])
    delete own.library[0].versions[0].source.asset
    vi.mocked(modsApi.state).mockResolvedValue(own)
    const { unmount } = render(<Page />)
    expect(await screen.findByRole('button', { name: 'Installed, 1' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByLabelText('Enable Dial In')).toBeChecked()
    expect(modsApi.refreshCatalogue).not.toHaveBeenCalled()
    expect(modsApi.updates).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Browse' }))
    await waitFor(() => expect(modsApi.refreshCatalogue).toHaveBeenCalledOnce())
    unmount()

    vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'radio' }]))
    render(<Page />)
    await waitFor(() => expect(modsApi.refreshCatalogue).toHaveBeenCalledTimes(2))
    expect(modsApi.updates).toHaveBeenCalledWith(HERE)
  })

  it('narrows, sorts and says when nothing matches', async () => {
    render(<Page />)
    await screen.findByRole('button', { name: /^Dial In/ })
    expect(names()).toEqual(['Dial In', 'Storm Season', 'Hookline'])
    await choose(screen.getByRole('combobox', { name: 'Sort by' }), 'Name')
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
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ generated: null, mods: [], unavailable: 'This runtime has no mod loader.' }))
    render(<Page />)
    expect(await screen.findByText('This runtime has no mod loader.')).toBeInTheDocument()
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

  const frame = async (name: string) => (await screen.findByRole('button', { name: new RegExp(`^${name}`) })).querySelector('.picture')!

  it('shows the symbol of a mod or of its kind when there is no picture of it', async () => {
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ mods: [cards[1], card('dial', 'Speed Dial', { icon: '<svg xmlns="x"/>' }), card('odd', 'Odd One', { categories: ['unheard-of'] })] }))
    render(<Page />)
    expect((await frame('Dial In')).querySelector('svg')).toHaveClass('lucide-music-2')
    expect((await frame('Speed Dial')).querySelector('img')).toHaveAttribute('src', 'data:image/svg+xml,%3Csvg%20xmlns%3D%22x%22%2F%3E')
    expect((await frame('Odd One')).querySelector('svg')).toHaveClass('lucide-puzzle')
    expect(modsApi.picture).not.toHaveBeenCalled()
  })

  it('takes the next picture when the first is gone, and the symbol when all are', async () => {
    vi.mocked(modsApi.picture).mockImplementation(async (_, id, index) => { if (id === 'lost' || index === 0) throw 'gone'; return `data:${id}/${index}` })
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ mods: [card('moved', 'Moved Link', { pictures: 3 }), card('lost', 'Broken Link', { pictures: 2 })] }))
    render(<Page />)
    await waitFor(async () => expect((await frame('Moved Link')).querySelector('img')).toHaveAttribute('src', 'data:moved/1'))
    await waitFor(async () => expect((await frame('Broken Link')).querySelector('svg')).toHaveClass('lucide-gamepad-2'))
    expect(vi.mocked(modsApi.picture).mock.calls.map(([list, id, index]) => `${list}/${id}/${index}`).sort()).toEqual(['windows/lost/0', 'windows/lost/1', 'windows/moved/0', 'windows/moved/1'])
  })

  it('shows the list at once and the pictures when they are found', async () => {
    const mods = [card('late', 'Late Picture', { list: 'native' })]
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ list: 'native', mods }))
    let find = (_: boolean) => {}
    vi.mocked(modsApi.refreshPictures).mockReturnValue(new Promise(resolve => { find = resolve }))
    render(<Page />)
    expect((await frame('Late Picture')).querySelector('svg')).toBeInTheDocument()
    vi.mocked(modsApi.catalogue).mockResolvedValue(list({ list: 'native', mods: [{ ...mods[0], pictures: 1 }] }))
    await waitFor(() => expect(modsApi.refreshPictures).toHaveBeenCalledOnce())
    find(true)
    await waitFor(async () => expect((await frame('Late Picture')).querySelector('img')).toBeInTheDocument())
    expect(modsApi.picture).toHaveBeenCalledExactlyOnceWith('native', 'late', 0, 'small')
  })

})

describe('A mod\'s page', () => {
  it('says everything an install does before the button is pressed', async () => {
    vi.mocked(modsApi.offer).mockResolvedValue(offer({
      steps: [step('hook', { replaces: { version: '1.0', listed: true, movedFrom: null } }), step('radio', { download: 0, digest: 'd' }), step('storm', { replaces: { version: '0.9', listed: false, movedFrom: null } })],
      turnsOff: [{ id: 'sun', name: 'Always Sunny' }], sharedHotkeys: [{ key: 'F7', with: 'CineCam' }],
    }))
    render(<Page />)
    await open('Storm Season')
    const what = await screen.findByRole('list', { name: 'What this does' })
    expect(within(what).getAllByRole('listitem').map(item => item.textContent)).toEqual([
      'Downloads 4.0 KiB in all', 'Replaces your own copy of Storm Season 0.9 with 1.6', 'Updates Hookline 1.0 with 1.6', 'Also turns on Dial In 1.6',
      'Turns off Always Sunny, which does not work with it', 'F7 is used by CineCam too',
    ])
    expect(screen.getByText(/runs inside the game's sandbox.*Pierhead does not check the code/)).toHaveTextContent('only if you trust Halden')
    expect(screen.getByText('Palms')).toHaveProperty('tagName', 'STRONG')
    expect(screen.getByRole('link', { name: 'github.com/example/storm' })).toBeInTheDocument()
  })

  describe('for a native Linux runtime', () => {
    const missing = { downloads: [{ name: 'Rust', size: 0 }], packages: ['git', 'gcc'], command: 'pacman -S --needed --noconfirm git gcc', help: null, optional: false }
    const built = offer({ steps: [step('hook', { digest: 'd-hook', download: 0, asset: null }), step('storm', { built: true, download: 0 })], download: 0 })
    beforeEach(() => {
      const plain = cards.map(card => ({ ...card, list: 'native' as const, downloads: 0, released: '', pictures: 0 }))
      vi.mocked(modsApi.catalogue).mockResolvedValue(list({ list: 'native', mods: plain }))
      vi.mocked(modsApi.catalogueEntry).mockImplementation(async (_, id) => ({
        ...page(id), ...plain.find(card => card.id === id)!, license: '', controls: 'F7 or RB + D-Pad Up opens it; Esc goes back', howToUse: 'Needs build 1.0.2.1. Report bugs there.', code: 'https://git.example/tree/5282c03/storm', upstream: 'https://github.com/example/first-storm',
      }))
      vi.mocked(modsApi.offer).mockResolvedValue(built)
    })

    it('distinguishes a signed script listing from its native host', async () => {
      vi.mocked(modsApi.catalogueEntry).mockResolvedValue({ ...page('storm'), list: 'native', viseScript: true })
      render(<Page />)
      await open('Storm Season')
      expect(await screen.findByText(/VISE runs this Luau script/)).toHaveTextContent('aVIary')
    })

    it('says that nobody vouches for the list, and sorts it by what is known', async () => {
      render(<Page />)
      expect(await screen.findByText(/collects these mods and does not vouch for them/)).toBeInTheDocument()
      expect(screen.queryByText(/curators review/)).toBeNull()
      const sort = screen.getByLabelText('Sort by')
      expect(sort).toHaveTextContent('Name')
      expect(await optionsOf(sort)).not.toContain('Most downloaded')
      expect(names()).toEqual(['Dial In', 'Hookline', 'Storm Season'])
    })

    it('links the exact code and says that it is built here', async () => {
      render(<Page />)
      await open('Storm Season')
      const what = await screen.findByRole('list', { name: 'What this does' })
      expect(within(what).getAllByRole('listitem').map(item => item.textContent)).toEqual([
        'Builds Storm Season from source on this computer, in a container without your files. That can take some minutes', 'Also turns on Hookline 1.6',
      ])
      expect(screen.getByRole('link', { name: 'exactly this code' })).toHaveAttribute('href', 'https://git.example/tree/5282c03/storm')
      expect(screen.getByText(/Nobody vouches for the mods in this list/)).toHaveTextContent('Verify it yourself')
      expect(screen.getByRole('link', { name: 'github.com/example/first-storm' })).toBeInTheDocument()
      expect(screen.queryByText('Licence')).toBeNull()
      const items = (title: string) => within(screen.getByRole('heading', { name: title }).closest('section')!).getAllByRole('listitem').map(item => item.textContent)
      expect(items('Controls')).toEqual(['F7 or RB + D-Pad Up opens it', 'Esc goes back'])
      expect(items('Good to know')).toEqual(['Needs build 1.0.2.1.', 'Report bugs there.'])
      expect(screen.getByRole('button', { name: 'Install' })).toBeEnabled()
    })

    it('shows what a build lacks and sends the shown command back', async () => {
      vi.mocked(modsApi.offer).mockResolvedValue({ ...built, missing })
      const accept = vi.spyOn(modsApi, 'acceptOffer').mockResolvedValue({ name: 'Storm Season', profile: 'Default', enabled: true, issues: [], kept: false })
      render(<Page />)
      await open('Storm Season')
      expect(await screen.findByText(missing.command)).toBeInTheDocument()
      expect(screen.getByText(/downloads Rust into/)).toBeInTheDocument()
      await userEvent.click(screen.getByRole('button', { name: 'Install' }))
      expect(accept).toHaveBeenCalledExactlyOnceWith({ ...built, missing })
    })

    it('says where the settings and files of an installed mod are', async () => {
      const mine = view([{ id: 'storm' }])
      mine.installations[0].availability = { state: 'available', contract: { adapterId: 'pengvin', release: '0.3.1', asiHosts: [], requiresConsent: true, mechanism: 'runtime-declared', formats: ['so'], layout: 'packages' } }
      mine.profiles!.profiles[0].mods[0].settings = ['storm/']
      vi.mocked(modsApi.state).mockResolvedValue(mine)
      const show = vi.spyOn(modsApi, 'openSettings').mockResolvedValue()
      render(<Page />)
      await userEvent.click(await screen.findByRole('button', { name: 'Browse' }))
      await open('Storm Season')
      expect(await screen.findByText(/in the game: Pause, Settings, PengVIn, Mods/)).toBeInTheDocument()
      await userEvent.click(screen.getByRole('button', { name: 'its own folder' }))
      expect(show).toHaveBeenCalledExactlyOnceWith(HERE, 'default', 'storm', 'storm/')
    })

    it('waits for programs that only the user can install', async () => {
      vi.mocked(modsApi.offer).mockResolvedValueOnce({ ...built, missing: { ...missing, command: null, help: 'Install them with your package manager.' } })
      render(<Page />)
      await open('Storm Season')
      expect(await screen.findByText(/Install them with your package manager/)).toBeInTheDocument()
      expect(screen.getByRole('button', { name: 'Install' })).toBeDisabled()
      await userEvent.click(screen.getByRole('button', { name: 'Look again' }))
      await waitFor(() => expect(screen.getByRole('button', { name: 'Install' })).toBeEnabled())
    })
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
      return { name: 'Storm Season', profile: 'Default', enabled: true, issues: [], kept: false }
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
    vi.spyOn(modsApi, 'acceptOffer').mockResolvedValueOnce({ name: 'Storm Season', profile: 'Default', enabled: true, issues: [], kept: false })
      .mockResolvedValueOnce({ name: 'Storm Season', profile: 'Default', enabled: false, issues: [{ kind: 'declaredIncompatibility', id: 'storm', with: 'hook', blocking: true }], kept: false })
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
      ? offer({ steps: [step('storm', { replaces: { version: '1.5', listed: true, movedFrom: null } })] }) : offer({ id: 'hook', name: 'Hookline', download: 0, steps: [step('hook', { download: 0, digest: 'd' })] }))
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

  it('leaves out a picture that is gone, and the whole frame when all are', async () => {
    const first = vi.mocked(modsApi.picture).mockImplementation(async (_, id, index) => { if (index === 0) throw 'gone'; return `data:${id}/${index}` })
    vi.mocked(modsApi.catalogueEntry).mockImplementation(async () => ({ ...page('storm'), id: 'half', pictures: 3 }))
    const { unmount } = render(<Page />)
    await open('Storm Season')
    expect(await screen.findByRole('img', { name: 'Storm Season, picture 1 of 2' })).toHaveAttribute('src', 'data:half/1')
    expect(within(screen.getByRole('group', { name: 'Pictures' })).getAllByRole('button')).toHaveLength(2)
    unmount()
    first.mockRejectedValue('gone')
    vi.mocked(modsApi.catalogueEntry).mockImplementation(async () => ({ ...page('storm'), id: 'none', pictures: 1 }))
    render(<Page />)
    await open('Storm Season')
    await waitFor(() => expect(document.querySelector('.gallery')).toBeNull())
    expect(screen.getByRole('button', { name: 'Install' })).toBeInTheDocument()
  })
})

/** A newer version of an installed mod. */
const update = (id: string, more: Partial<Offer> = {}, plain = true): Update => ({
  offer: offer({ id, name: cards.find(card => card.id === id)!.name, identity: `new-${id}`, steps: [step(id, { replaces: { version: '1.0', listed: true, movedFrom: null } })], ...more }), plain, card: null,
  notes: [{ version: '1.6', released: '2026-12-24', size: 2048, changelog: `- ${id} got better` }],
})
const done = (name: string, more = {}) => ({ name, profile: 'Default', enabled: true, issues: [], kept: false, ...more })

describe('Updates', () => {
  const three = [{ id: 'storm', version: '1.0' }, { id: 'radio', version: '1.0' }, { id: 'hook', version: '1.0' }]
  const updates = async () => within(await screen.findByRole('region', { name: 'Updates' }))

  it('names them, says what is new and makes one on its own', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view(three))
    vi.mocked(modsApi.updates).mockResolvedValue([update('storm'), update('radio')])
    const accept = vi.spyOn(modsApi, 'acceptOffer').mockResolvedValue(done('Dial In'))
    render(<Page />)
    const panel = await updates()
    expect(panel.getByRole('heading', { name: '2 updates' })).toBeInTheDocument()
    expect(panel.getByText(/^Storm Season 1\.6 and Dial In 1\.6\./)).toBeInTheDocument()
    expect(panel.getByText('radio got better')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Update Hookline' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Update Dial In' }))
    expect(accept).toHaveBeenCalledExactlyOnceWith(update('radio').offer)
    expect(await screen.findByText('Dial In is updated to 1.6. The next Play loads it.')).toBeInTheDocument()
  })

  it('makes all of them one after the other, each as it is by then', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view(three))
    const all = [update('hook'), update('storm'), update('radio')]
    vi.mocked(modsApi.updates).mockResolvedValue(all)
    const accept = vi.spyOn(modsApi, 'acceptOffer').mockImplementation(async ({ id, name }) => {
      if (id === 'hook') {
        // Hookline fails, and Storm Season is another offer now.
        vi.mocked(modsApi.updates).mockResolvedValue([update('hook'), update('storm', { identity: 'newer' }), update('radio')])
        throw 'The download was damaged.'
      }
      return done(name)
    })
    render(<Page />)
    await userEvent.click((await updates()).getByRole('button', { name: 'Update all' }))
    expect(await screen.findByText('Updated Storm Season and Dial In. Hookline: The download was damaged.')).toBeInTheDocument()
    expect(accept.mock.calls.map(([{ id, identity }]) => `${id} ${identity}`)).toEqual(['hook new-hook', 'storm newer', 'radio new-radio'])
  })

  it('stops when it is cancelled and says what was done', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view(three))
    vi.mocked(modsApi.updates).mockResolvedValue([update('hook'), update('storm'), update('radio')])
    let fail = (_: string) => {}
    const accept = vi.spyOn(modsApi, 'acceptOffer').mockResolvedValueOnce(done('Hookline')).mockReturnValue(new Promise((_, reject) => { fail = reject }))
    vi.spyOn(api, 'cancelRuntimeInstall').mockImplementation(async () => { fail('Cancelled. Nothing was installed.') })
    render(<Page />)
    await userEvent.click((await updates()).getByRole('button', { name: 'Update all' }))
    const busy = await screen.findByRole('group', { name: 'Updating Storm Season, 2 of 3' })
    expect(screen.queryByRole('region', { name: 'Updates' })).toBeNull()
    await userEvent.click(within(busy).getByRole('button', { name: 'Cancel the install' }))
    expect(await screen.findByText('Updated Hookline. Cancelled. The others are as before.')).toBeInTheDocument()
    expect(accept).toHaveBeenCalledTimes(2)
  })

  it('leaves out one that brings something new, says what, and leads to its page', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view([three[0], { ...three[1], locked: true }]))
    const moved = step('storm', { homepage: 'https://github.com/other/storm', replaces: { version: '1.0', listed: true, movedFrom: 'https://github.com/example/storm' } })
    const look = update('storm', { steps: [step('hook'), step('radio', { replaces: { version: '1.0', listed: true, movedFrom: null } }), moved], turnsOff: [{ id: 'sun', name: 'Always Sunny' }] }, false)
    vi.mocked(modsApi.updates).mockResolvedValue([look])
    vi.mocked(modsApi.offer).mockResolvedValue(look.offer)
    render(<Page />)
    const panel = await updates()
    expect(panel.getByText(/^Storm Season 1\.6 needs a look first/)).toHaveTextContent(
      'It also installs Hookline. It updates Dial In, which you keep on its version. Storm Season now comes from github.com/other/storm, no longer from github.com/example/storm. It turns off Always Sunny, which does not work with it.')
    expect(panel.queryByRole('button', { name: /^Update/ })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Look at the update of Storm Season' }))
    expect(await screen.findByRole('button', { name: 'Update to 1.6' })).toBeEnabled()
    expect(screen.getByText('Storm Season now comes from github.com/other/storm, no longer from github.com/example/storm')).toBeInTheDocument()
  })

  it('says why the old version stays when the new one does not go with the others', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view(three))
    vi.mocked(modsApi.updates).mockResolvedValue([update('storm')])
    vi.spyOn(modsApi, 'acceptOffer').mockResolvedValue(done('Storm Season', { enabled: false, kept: true, issues: [{ kind: 'fileCollision', path: 'list.txt', mods: ['radio', 'storm'], winner: null, blocking: true }] }))
    render(<Page />)
    await userEvent.click((await updates()).getByRole('button', { name: 'Update' }))
    expect(await screen.findByText(/^Storm Season stays on 1\.0, because 1\.6 does not go with your other mods\. list\.txt is supplied by/)).toBeInTheDocument()
  })

  it('goes back one version and keeps a mod on it', async () => {
    vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'storm', previous: '1.5' }]))
    const edit = vi.spyOn(modsApi, 'edit').mockImplementation(async (_, change) => {
      const back = change.action === 'goBack' || (change.action === 'setLocked' && change.locked)
      vi.mocked(modsApi.state).mockResolvedValue(view([{ id: 'storm', version: '1.5', locked: back }]))
    })
    render(<Page />)
    await userEvent.click(await screen.findByRole('button', { name: 'Storm Season 1.6' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Go back to 1.5' }))
    expect(edit).toHaveBeenLastCalledWith(HERE, { action: 'goBack', profile: 'default', modId: 'storm' })
    expect(await screen.findByRole('checkbox', { name: 'Stay on 1.5' })).toBeChecked()
    expect(screen.queryByRole('button', { name: /^Go back to/ })).toBeNull()
    // It can still be updated on purpose.
    expect(await screen.findByRole('button', { name: 'Update to 1.6' })).toBeEnabled()
    await userEvent.click(screen.getByRole('button', { name: 'Back to your mods' }))
    expect(screen.getByText(/Stays on this version/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Storm Season 1.5' }))
    await userEvent.click(await screen.findByRole('checkbox', { name: 'Stay on 1.5' }))
    expect(edit).toHaveBeenLastCalledWith(HERE, { action: 'setLocked', profile: 'default', modId: 'storm', locked: false })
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
