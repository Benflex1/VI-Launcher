import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'
import { api, type CatalogRuntime, type FoundRuntime, type InstallOutcome, type Missing, type RemovedRuntime, type RuntimeVersion } from '@/lib/api'
import { pickPath } from '@/lib/picker'
import { useRuntimeInstalls } from './runtime-install'
import { RuntimesPage } from './runtimes'
import { alternateRuntime, makeSetup, runtime } from '@/test/fixtures'
import { actionsOf, choose, optionsOf, pick } from '@/test/menus'


const art = { portrait: 'cA==', wide: 'dw==', hero: 'aA==' }
vi.mock('@/lib/picker', () => ({ pickPath: vi.fn() }))
vi.mock('@/lib/steam-art', () => ({ steamArt: async () => art }))

type Overrides = {
  setup?: ReturnType<typeof makeSetup>
  select?: (id: string) => void
  refresh?: () => void
  importRuntime?: (folder: string, descriptor?: string) => void
  restore?: (runtime: RemovedRuntime) => void
  open?: (page: 'Graphics' | 'Saves') => void
  onInstalled?: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
}

const run = async (action: () => Promise<void>) => { await action() }

/** The app holds the installs and tells how they ended. */
function Page({ setup = makeSetup(), select = vi.fn(), refresh = vi.fn(), importRuntime = vi.fn(), restore = vi.fn(), open = vi.fn(), onInstalled = async () => undefined }: Overrides) {
  const [said, setSaid] = useState('')
  const installs = useRuntimeInstalls({ say: setSaid, onInstalled, onDeleted: refresh })
  return <><RuntimesPage setup={setup} installs={installs} pending={false} active={false} run={run} select={select} refresh={refresh}
    installation={vi.fn()} importRuntime={importRuntime} restore={restore} open={open} /><p>{said}</p></>
}

function runtimesPage({ catalog = [], found = [], ...overrides }: Overrides & { catalog?: CatalogRuntime[]; found?: FoundRuntime[] } = {}) {
  vi.spyOn(api, 'runtimeCatalog').mockResolvedValue(catalog)
  vi.spyOn(api, 'refreshRuntimeCatalog').mockResolvedValue(false)
  vi.spyOn(api, 'foundRuntimes').mockResolvedValue(found)
  return <Page {...overrides} />
}

const entry = (name: string) => within(screen.getByRole('group', { name: 'All runtimes' })).findByRole('button', { name: new RegExp(`^${name}`) })
/** Opens an entry of the list. */
const show = async (name: string) => { await userEvent.click(await entry(name)) }

describe('Runtime import and selection', () => {
  it('passes the selected folder and optional descriptor to the backend', async () => {
    const importRuntime = vi.fn()
    render(runtimesPage({ importRuntime }))
    await userEvent.click(screen.getByRole('button', { name: 'Use one from a folder' }))
    await userEvent.type(screen.getByLabelText('Runtime folder'), '/srv/New Runtime')
    await userEvent.click(screen.getByRole('button', { name: 'Import runtime' }))
    expect(screen.getByRole('alertdialog')).toHaveTextContent(/Make sure the runtime in \/srv\/New Runtime is safe/)
    expect(importRuntime).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, import' }))
    expect(importRuntime).toHaveBeenCalledWith('/srv/New Runtime', undefined, true)
  })

  it('imports a chosen folder in one step', async () => {
    vi.mocked(pickPath).mockResolvedValue('/srv/Runtime')
    const importRuntime = vi.fn()
    render(runtimesPage({ importRuntime }))
    await userEvent.click(screen.getByRole('button', { name: 'Use one from a folder' }))
    await userEvent.click(screen.getByRole('button', { name: /Choose folder/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'I trust it, import' }))
    expect(importRuntime).toHaveBeenCalledWith('/srv/Runtime', undefined, true)
  })

  it('selects a runtime installation', async () => {
    const select = vi.fn()
    render(runtimesPage({
      setup: makeSetup({ runtimes: [runtime, alternateRuntime], prefs: { selected: runtime.id, settings: {} } }),
      select,
    }))
    await show(alternateRuntime.name)
    await userEvent.click(screen.getByRole('button', { name: 'Use this runtime' }))
    expect(select).toHaveBeenCalledWith(alternateRuntime.id)
  })
})

describe('Runtime installs', () => {
  const larpcityCost = 'That takes about 2 to 5 minutes and 4 GB of disk space. DLSS and FSR come from NVIDIA and AMD.'
  const vodka: CatalogRuntime = {
    id: 'vodka', name: 'VODKA', url: 'https://github.com/skuza-oss/vodka', summary: 'Portable runtime.', note: null, installed: null, buildCost: 'That takes about 5 to 10 minutes and 6 GB of disk space.',
  }
  const larpcity: CatalogRuntime = {
    id: 'larpcity', name: 'LarpCity', url: 'https://git.larpcity.xyz/larpcity/larp', summary: 'Linux package.', note: null,
    installed: { tag: 'v1.3.1', asset: 'larp-v1.3.1-linux-linux-FULL.zip', sha256: 'a'.repeat(64), installedAt: 1 }, present: true, buildCost: larpcityCost,
  }

  it('asks the user to make sure a runtime is safe before installing it', async () => {
    const onInstalled = vi.fn().mockResolvedValue(undefined)
    const install = vi.spyOn(api, 'installRuntime').mockResolvedValue({ id: 'vodka', tag: 'v0.7.0', unchanged: false })
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    render(runtimesPage({ onInstalled, catalog: [vodka, larpcity] }))
    await show('VODKA')
    await userEvent.click(await screen.findByRole('button', { name: 'Install VODKA' }))
    const warning = screen.getByRole('alertdialog', { name: 'Trust VODKA?' })
    expect(warning).toHaveTextContent('Make sure VODKA is safe before you use it')
    expect(install).not.toHaveBeenCalled()
    await userEvent.click(within(warning).getByRole('button', { name: 'I trust it, install' }))
    await waitFor(() => expect(onInstalled).toHaveBeenCalledWith({ id: 'vodka', tag: 'v0.7.0', unchanged: false }, true))
    expect(install).toHaveBeenCalledWith('vodka', vodka.url, true, undefined)
    expect(await screen.findByText(/VODKA v0.7.0 is installed and selected/)).toBeInTheDocument()
  })

  it('warns on the card when a package cannot be traced to its tag', async () => {
    const warning = 'This VIctory Bogdy v2.4.0 package says it was built from commit d188cf0a, but the v2.4.0 tag is commit c04aca807b4d.'
    const bogdy: CatalogRuntime = {
      id: 'victory-bogdy', name: 'VIctory Bogdy', url: 'https://git.victorybogdy.com/victory-bogdy/victory-bogdy', summary: 'AMD runtime.', note: null,
      installed: { tag: 'v2.4.0', asset: 'victory-bogdy-v2.4.0-windows-x64-x86-64-v3.zip', sha256: 'a'.repeat(64), installedAt: 1, sourceWarning: warning },
    }
    render(runtimesPage({ catalog: [bogdy, larpcity] }))
    await show('VIctory Bogdy')
    const alert = await screen.findByRole('note', { name: 'Source of VIctory Bogdy' })
    expect(alert).toHaveTextContent(warning)
    await show('LarpCity')
    expect(screen.queryByRole('note', { name: /^Source of/ })).not.toBeInTheDocument()
  })

  it('says on the card when an update could not add FSR', async () => {
    const warning = "AMD FSR could not be downloaded, so FSR settings use the game's own upscaler. Update tries again."
    const vodka: CatalogRuntime = {
      id: 'vodka', name: 'VODKA', url: 'https://github.com/vodka-evail/vodka', summary: 'Runtime.', note: null, buildCost: 'That takes long.',
      installed: { tag: 'v0.7.6', asset: 'vodka-win64.zip', sha256: 'a'.repeat(64), installedAt: 1, extrasWarning: warning },
    }
    render(runtimesPage({ catalog: [vodka, larpcity] }))
    await show('VODKA')
    expect(await screen.findByRole('note', { name: 'Missing files of VODKA' })).toHaveTextContent(warning)
    await show('LarpCity')
    expect(screen.queryByRole('note', { name: /^Missing files of/ })).not.toBeInTheDocument()
  })

  it('keeps an installed runtime whose project ended, without install, update, build or its dead link', async () => {
    const retired: CatalogRuntime = {
      ...vodka, buildCost: null, buildFiles: true, present: true, retired: 'Its developer ended the project on 24 December 2026. Your copy keeps working.',
      installed: {
        tag: 'v0.7.6', asset: 'source', sha256: '', installedAt: 1, built: { gitRef: 'v0.7.6', commit: 'a'.repeat(40) },
        extrasWarning: 'AMD FSR could not be downloaded. Update tries again.',
      },
    }
    render(runtimesPage({ catalog: [retired, larpcity] }))
    expect(await entry('VODKA')).toHaveTextContent('v0.7.6, built here, no longer available')
    await show('VODKA')
    expect(screen.getByText(/Your copy keeps working/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /(Install|Update|Build) VODKA/ })).toBeNull()
    expect(screen.queryByText(/skuza-oss/)).toBeNull()
    expect(screen.queryByText(/Update tries again/)).toBeNull()
    expect(await actionsOf('More about VODKA')).toEqual(['Remove build files of VODKA', 'Delete VODKA'])
    await show('LarpCity')
    expect(screen.getByRole('button', { name: 'Update LarpCity' })).toBeInTheDocument()
  })

  it('uses a runtime another installer made, after one question', async () => {
    const pengvin = { id: 'pengvin', name: 'PengVIn', root: '/home/player/.local/share/PengVIn', problem: null }
    const onInstalled = vi.fn().mockResolvedValue(undefined)
    const use = vi.spyOn(api, 'useFoundRuntime').mockResolvedValue('pengvin')
    render(runtimesPage({ found: [pengvin], catalog: [larpcity], onInstalled }))
    expect(await entry('PengVIn')).toHaveTextContent('Found here')
    await show('PengVIn')
    expect(screen.getByText(/already installed in \/home\/player\/.local\/share\/PengVIn/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Use PengVIn' }))
    expect(screen.getByRole('alertdialog')).toHaveTextContent(/Make sure PengVIn is safe/)
    expect(use).not.toHaveBeenCalled()
    vi.mocked(api.foundRuntimes).mockResolvedValue([])
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, use it' }))
    expect(use).toHaveBeenCalledWith('pengvin')
    expect(onInstalled).toHaveBeenCalledWith({ id: 'pengvin', tag: '', unchanged: false }, true)
    expect(await screen.findByText(/ready and selected, with its saves/)).toBeInTheDocument()
    await waitFor(() => expect(screen.queryByText('Found here')).toBeNull())
  })

  it('builds PengVIn after saying what that takes, shows how far it is, and can cancel', async () => {
    const pengvin: CatalogRuntime = {
      id: 'pengvin', name: 'PengVIn', url: 'https://radicle.network/nodes/iris.radicle.network/rad:z2K8', summary: 'Native.', note: null,
      installed: null, present: false, cost: 'That takes about 5 to 10 minutes and 6 GB of disk space.',
    }
    let finish: (outcome: InstallOutcome) => void = () => undefined
    const build = vi.spyOn(api, 'buildRuntime').mockReturnValue(new Promise(resolve => { finish = resolve }))
    const cancel = vi.spyOn(api, 'cancelRuntimeInstall').mockResolvedValue(undefined)
    vi.spyOn(api, 'installProgress').mockResolvedValue({ id: 'pengvin', phase: 'Building', received: 120, total: 557 })
    render(runtimesPage({ catalog: [pengvin] }))
    await show('PengVIn')
    await userEvent.click(await screen.findByRole('button', { name: 'Install PengVIn' }))
    expect(screen.getByRole('alertdialog')).toHaveTextContent(/about 5 to 10 minutes and 6 GB/)
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, install' }))
    expect(build).toHaveBeenCalledWith('pengvin', pengvin.url, true, undefined)
    expect(await screen.findByText(/Building, part 120 of 557/)).toBeInTheDocument()
    expect(screen.getByRole('progressbar')).toHaveAttribute('value', '120')
    await userEvent.click(screen.getByRole('button', { name: 'Cancel the install' }))
    expect(cancel).toHaveBeenCalled()

    const installed = { tag: '0.3.2', asset: '', sha256: '', installedAt: 0, built: { gitRef: 'main', commit: 'd3d6687c8650' } }
    vi.mocked(api.runtimeCatalog).mockResolvedValue([{ ...pengvin, installed, present: true }])
    finish({ id: 'pengvin', tag: '0.3.2', unchanged: false })
    expect(await screen.findByText(/PengVIn 0.3.2 is built and installed and selected/)).toBeInTheDocument()
    await userEvent.click(await screen.findByRole('button', { name: 'Update PengVIn' }))
    expect(build).toHaveBeenLastCalledWith('pengvin', pengvin.url, false, undefined)
    finish({ id: 'pengvin', tag: '0.3.2', unchanged: true })
    await waitFor(() => expect(screen.getByRole('button', { name: 'More about PengVIn' })).toBeEnabled())
    await pick('More about PengVIn', 'Delete PengVIn')
    expect(screen.getByRole('alertdialog')).toHaveTextContent(/saves, settings and mods stay; its mod profiles are deleted/)
  })

  it('says which runtime to take on this computer, and why', async () => {
    const why = 'It runs directly on Linux, without Proton, and supports your AMD card.'
    render(runtimesPage({ catalog: [{ ...larpcity, id: 'pengvin', name: 'PengVIn', installed: null, recommended: why }, { ...vodka, retired: null }] }))
    expect(await entry('PengVIn')).toHaveTextContent('Recommended')
    await show('PengVIn')
    expect(screen.getByText(`Recommended for this computer. ${why}`)).toBeInTheDocument()
    await show('VODKA')
    expect(screen.getByRole('button', { name: 'Install VODKA' })).toBeEnabled()
  })

  it('says why a found runtime cannot be used', async () => {
    const problem = 'PengVIn keeps its saves in /mnt/nas, outside its own folder, where Pierhead cannot back them up.'
    render(runtimesPage({ found: [{ id: 'pengvin', name: 'PengVIn', root: null, problem }] }))
    await show('PengVIn')
    expect(await screen.findByText(problem)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Use PengVIn' })).toBeNull()
  })

  it('says when a host no longer offers a project, and lets the user try again', async () => {
    const reason = 'GitHub has blocked this project, so it cannot be installed or updated.'
    const listed = { ...vodka }
    const install = vi.spyOn(api, 'installRuntime').mockRejectedValueOnce('Could not get VODKA: GitHub has blocked the project. Nothing was installed.')
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    const page = runtimesPage({ catalog: [listed] })
    vi.mocked(api.runtimeCatalog).mockResolvedValueOnce([listed]).mockResolvedValue([{ ...listed, unavailable: reason }])
    render(page)
    await show('VODKA')
    await userEvent.click(await screen.findByRole('button', { name: 'Install VODKA' }))
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, install' }))
    expect(await screen.findByText('No longer available')).toBeInTheDocument()
    expect(screen.getByText(reason)).toBeInTheDocument()
    expect(screen.getByText(/Nothing was installed/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /(Install|Update|Build) VODKA/ })).toBeNull()
    expect(screen.queryByText(/skuza-oss/)).toBeNull()

    install.mockResolvedValue({ id: 'vodka', tag: 'v0.7.6', unchanged: false })
    vi.mocked(api.runtimeCatalog).mockResolvedValue([{ ...listed, installed: { tag: 'v0.7.6', asset: 'vodka-win64.zip', sha256: 'a'.repeat(64), installedAt: 1 } }])
    await userEvent.click(screen.getByRole('button', { name: 'Try VODKA again' }))
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, install' }))
    expect(await screen.findByRole('button', { name: 'Update VODKA' })).toBeInTheDocument()
    expect(screen.queryByText('No longer available')).toBeNull()
  })

  it('names what comes with an install and sends back the command it showed', async () => {
    const missing: Missing = {
      downloads: [{ name: 'GE-Proton', size: 599_002_993 }],
      packages: ['bubblewrap'], command: 'dnf install -y bubblewrap', help: 'Run this in a terminal: sudo dnf …', optional: true, why: null,
    }
    const install = vi.spyOn(api, 'installRuntime').mockResolvedValue({ id: 'vodka', tag: 'v0.7.0', unchanged: false })
    render(runtimesPage({ catalog: [{ ...vodka, missing }, { ...larpcity, missing }] }))
    await show('VODKA')
    await userEvent.click(await screen.findByRole('button', { name: 'Install VODKA' }))
    const question = screen.getByRole('alertdialog')
    expect(question).toHaveTextContent('downloads GE-Proton (')
    expect(question).toHaveTextContent('installs bubblewrap, which keeps the game off the network. It asks for your password and runs: dnf install -y bubblewrap')
    await userEvent.click(within(question).getByRole('button', { name: 'I trust it, install' }))
    await waitFor(() => expect(install).toHaveBeenCalledWith('vodka', vodka.url, true, missing.command))

    // An update asks only because something is missing, not for trust again.
    await show('LarpCity')
    await userEvent.click(await screen.findByRole('button', { name: 'Update LarpCity' }))
    const update = screen.getByRole('alertdialog', { name: 'Update LarpCity?' })
    expect(update).not.toHaveTextContent('Nobody reviewed')
    await userEvent.click(within(update).getByRole('button', { name: 'Update' }))
    await waitFor(() => expect(install).toHaveBeenCalledWith('larpcity', larpcity.url, false, missing.command))
  })

  it('looks again after the user installed packages by hand', async () => {
    const missing: Missing = { downloads: [], packages: ['gcc', 'git'], command: null, help: 'Install gcc and git with your distribution\'s package manager.', optional: false }
    const install = vi.spyOn(api, 'installRuntime')
    render(runtimesPage({ catalog: [{ ...vodka, missing }] }))
    await show('VODKA')
    await userEvent.click(await screen.findByRole('button', { name: 'Install VODKA' }))
    const question = screen.getByRole('alertdialog')
    expect(question).toHaveTextContent("It also needs gcc and git. Install gcc and git with your distribution's package manager.")
    expect(within(question).queryByRole('button', { name: /I trust it/ })).not.toBeInTheDocument()

    vi.mocked(api.runtimeCatalog).mockResolvedValue([vodka])
    await userEvent.click(within(question).getByRole('button', { name: 'Look again' }))
    expect(await within(screen.getByRole('alertdialog')).findByRole('button', { name: 'I trust it, install' })).toBeEnabled()
    expect(install).not.toHaveBeenCalled()
  })

  it('updates an installed runtime without asking again', async () => {
    const installed = { ...vodka, installed: { tag: 'v0.7.6', asset: 'vodka-win64.zip', sha256: 'a'.repeat(64), installedAt: 1 } }
    const install = vi.spyOn(api, 'installRuntime').mockResolvedValue({ id: 'vodka', tag: 'v0.7.6', unchanged: true })
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    render(runtimesPage({ catalog: [installed] }))
    await show('VODKA')
    expect(await entry('VODKA')).toHaveTextContent('v0.7.6')
    await userEvent.click(screen.getByRole('button', { name: 'Update VODKA' }))
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(install).toHaveBeenCalledWith('vodka', vodka.url, false, undefined)
    expect(await screen.findByText(/already installed/)).toBeInTheDocument()
  })

  it('builds from source after one question that says what that takes and brings', async () => {
    const onInstalled = vi.fn().mockResolvedValue(undefined)
    const build = vi.spyOn(api, 'buildRuntime').mockResolvedValue({ id: 'vodka', tag: 'v0.7.6', unchanged: false })
    const install = vi.spyOn(api, 'installRuntime')
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    const buildMissing: Missing = {
      downloads: [{ name: 'cargo-xwin', size: 3_766_961 }, { name: 'Rust', size: 0 }],
      packages: ['clang', 'lld'], command: 'dnf install -y clang lld', help: 'Run this in a terminal: sudo dnf …', optional: false,
    }
    render(runtimesPage({ onInstalled, catalog: [{ ...vodka, buildMissing }] }))
    await show('VODKA')
    await pick('More about VODKA', 'Build VODKA from source')
    const question = screen.getByRole('alertdialog', { name: 'Trust VODKA?' })
    expect(question).toHaveTextContent('5 to 10 minutes and 6 GB')
    expect(question).toHaveTextContent(/downloads cargo-xwin and Rust \(/)
    expect(question).toHaveTextContent('runs: dnf install -y clang lld')
    expect(build).not.toHaveBeenCalled()
    await userEvent.click(within(question).getByRole('button', { name: 'I trust it, build' }))
    await waitFor(() => expect(build).toHaveBeenCalledWith('vodka', vodka.url, true, 'dnf install -y clang lld'))
    expect(install).not.toHaveBeenCalled()
    expect(onInstalled).toHaveBeenCalledWith({ id: 'vodka', tag: 'v0.7.6', unchanged: false }, true)
    expect(await screen.findByText(/VODKA v0.7.6 is built and installed and selected/)).toBeInTheDocument()
  })

  it('asks before a build replaces a download, also when nothing is missing', async () => {
    const build = vi.spyOn(api, 'buildRuntime').mockResolvedValue({ id: 'larpcity', tag: 'v1.3.1', unchanged: false })
    render(runtimesPage({ catalog: [{ ...larpcity, buildFiles: true }] }))
    await show('LarpCity')
    // A build that was cancelled left them.
    expect(await actionsOf('More about LarpCity')).toContain('Remove build files of LarpCity')
    await pick('More about LarpCity', 'Build LarpCity from source')
    const question = screen.getByRole('alertdialog', { name: 'Build LarpCity from source?' })
    expect(question).toHaveTextContent('DLSS and FSR come from NVIDIA and AMD')
    expect(question).toHaveTextContent('saves and settings stay')
    await userEvent.click(within(question).getByRole('button', { name: 'Build' }))
    await waitFor(() => expect(build).toHaveBeenCalledWith('larpcity', larpcity.url, false, undefined))
  })

  it('updates a built install by building and offers to remove its build files', async () => {
    const built = { ...vodka, buildFiles: true, installed: { tag: 'v0.7.6', asset: 'source', sha256: '', installedAt: 1, built: { gitRef: 'v0.7.6', commit: 'a'.repeat(40) } } }
    const build = vi.spyOn(api, 'buildRuntime').mockResolvedValue({ id: 'vodka', tag: 'v0.7.6', unchanged: true })
    const install = vi.spyOn(api, 'installRuntime')
    const removeFiles = vi.spyOn(api, 'removeBuildFiles').mockResolvedValue(3 * 1024 * 1024 * 1024)
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    render(runtimesPage({ catalog: [built] }))
    expect(await entry('VODKA')).toHaveTextContent('v0.7.6, built here')
    await show('VODKA')
    await userEvent.click(screen.getByRole('button', { name: 'Update VODKA' }))
    await waitFor(() => expect(build).toHaveBeenCalledWith('vodka', vodka.url, false, undefined))
    expect(install).not.toHaveBeenCalled()
    await pick('More about VODKA', 'Remove build files of VODKA')
    await waitFor(() => expect(removeFiles).toHaveBeenCalledWith('vodka'))
    expect(await screen.findByText(/Removed 3.* of build files from VODKA/)).toBeInTheDocument()
  })

  it('asks for trust again before updating a runtime whose project moved', async () => {
    const moved: CatalogRuntime = { ...larpcity, url: 'https://github.com/newhome/larp', movedFrom: larpcity.url }
    const install = vi.spyOn(api, 'installRuntime').mockResolvedValue({ id: 'larpcity', tag: 'v1.4.0', unchanged: false })
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    render(runtimesPage({ catalog: [moved] }))
    await show('LarpCity')
    await userEvent.click(await screen.findByRole('button', { name: 'Update LarpCity' }))
    const warning = screen.getByRole('alertdialog', { name: 'Trust LarpCity?' })
    expect(warning).toHaveTextContent('Your copy came from git.larpcity.xyz/larpcity/larp')
    expect(warning).toHaveTextContent('github.com/newhome/larp')
    expect(install).not.toHaveBeenCalled()
    await userEvent.click(within(warning).getByRole('button', { name: 'I trust it, install' }))
    await waitFor(() => expect(install).toHaveBeenCalledWith('larpcity', moved.url, true, undefined))
  })

  it('says before an install that the computer lacks something', async () => {
    const unmet = ['an AMD (Radeon RX 6000 or newer) graphics card']
    render(runtimesPage({ catalog: [{ ...larpcity, movedFrom: 'https://old.example/larp', unmet }] }))
    await show('LarpCity')
    await userEvent.click(await screen.findByRole('button', { name: 'Update LarpCity' }))
    const warning = screen.getByRole('alertdialog', { name: 'Trust LarpCity?' })
    expect(warning).toHaveTextContent('needs an AMD (Radeon RX 6000 or newer) graphics card, which this computer does not have')
    expect(warning).toHaveTextContent('It replaces the version you have.')
  })

  it('shows the known list at once and the new one when it changed', async () => {
    const page = runtimesPage({ catalog: [larpcity] })
    let answer: (changed: boolean) => void = () => undefined
    vi.spyOn(api, 'refreshRuntimeCatalog').mockReturnValue(new Promise(resolve => { answer = resolve }))
    render(page)
    expect(await entry('LarpCity')).toBeInTheDocument()
    vi.spyOn(api, 'runtimeCatalog').mockResolvedValue([larpcity, vodka])
    answer(true)
    expect(await entry('VODKA')).toHaveTextContent('Not installed')
  })

  it('keeps the known list without a message when it cannot be refreshed', async () => {
    const page = runtimesPage({ catalog: [larpcity] })
    vi.spyOn(api, 'refreshRuntimeCatalog').mockRejectedValue('offline')
    render(page)
    expect(await entry('LarpCity')).toBeInTheDocument()
    expect(screen.queryByText(/offline/)).toBeNull()
  })

  it('says what the computer lacks for a runtime', async () => {
    render(runtimesPage({ catalog: [{ ...vodka, unmet: ['a processor with AVX2', 'an AMD graphics card'] }, larpcity] }))
    await show('VODKA')
    expect(await screen.findByRole('note', { name: 'Requirements of VODKA' }))
      .toHaveTextContent('It needs a processor with AVX2 and an AMD graphics card, which this computer does not have.')
    await show('LarpCity')
    expect(screen.queryByRole('note', { name: /^Requirements of/ })).toBeNull()
  })

  it('cancels a running build', async () => {
    vi.spyOn(api, 'buildRuntime').mockReturnValue(new Promise(() => undefined))
    vi.spyOn(api, 'installProgress').mockResolvedValue({ id: 'vodka', phase: 'Building, Compiling larp-gpu', received: 3, total: 0 })
    const cancel = vi.spyOn(api, 'cancelRuntimeInstall').mockResolvedValue(undefined)
    const installed = { ...vodka, installed: { tag: 'v0.7.6', asset: 'vodka-win64.zip', sha256: 'a'.repeat(64), installedAt: 1 } }
    render(runtimesPage({ catalog: [installed] }))
    await show('VODKA')
    await pick('More about VODKA', 'Build VODKA from source')
    await userEvent.click(within(screen.getByRole('alertdialog', { name: 'Build VODKA from source?' })).getByRole('button', { name: 'Build' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Cancel the install' }))
    expect(cancel).toHaveBeenCalled()
  })

  it('deletes an install and everything in its folder after asking', async () => {
    const refresh = vi.fn()
    const remove = vi.spyOn(api, 'deleteRuntime').mockResolvedValue(undefined)
    render(runtimesPage({ refresh, catalog: [larpcity, vodka] }))
    await show('VODKA')
    expect(await actionsOf('More about VODKA')).toEqual(['Build VODKA from source'])
    await show('LarpCity')
    await pick('More about LarpCity', 'Delete LarpCity')
    const warning = screen.getByRole('alertdialog', { name: 'Delete LarpCity?' })
    expect(warning).toHaveTextContent(/saves, settings, mod profiles, Proton prefix and caches/)
    expect(remove).not.toHaveBeenCalled()
    await userEvent.click(within(warning).getByRole('button', { name: 'Delete LarpCity' }))
    await waitFor(() => expect(remove).toHaveBeenCalledWith('larpcity', 'LarpCity'))
    expect(refresh).toHaveBeenCalled()
    expect(await screen.findByText('LarpCity was deleted.')).toBeInTheDocument()
  })

  it('offers one way to delete a runtime that Pierhead can delete itself', async () => {
    const own = { ...runtime, id: 'larpcity', name: 'LarpCity', trust: 'user' as const, removal: { folderStays: null } }
    render(runtimesPage({ catalog: [larpcity], setup: makeSetup({ runtimes: [own] }) }))
    await screen.findByRole('button', { name: 'Update LarpCity' })
    expect(await actionsOf('More about LarpCity')).toEqual(['Open folder', 'Build LarpCity from source', 'Remove LarpCity from Pierhead', 'Delete LarpCity'])
    await pick('More about LarpCity', 'Delete LarpCity')
    expect(screen.getByRole('alertdialog', { name: 'Delete LarpCity?' })).toBeInTheDocument()
  })
})

describe('Versions of an installed runtime', () => {
  const larpcity: CatalogRuntime = {
    id: 'larpcity', name: 'LarpCity', url: 'https://git.larpcity.xyz/larpcity/larp', summary: 'Linux package.', note: null, present: true,
    installed: { tag: 'v1.3.1', asset: 'larp.zip', sha256: 'a'.repeat(64), installedAt: 1 }, previous: 'v1.3.0',
  }
  const version = (id: string, more: Partial<RuntimeVersion> = {}): RuntimeVersion =>
    ({ id, version: id, prerelease: false, released: '2026-12-20', size: 1024 ** 3, changelog: `- Notes of ${id}`, here: null, ...more })
  const versions = [version('v1.4-rc.1', { prerelease: true }), version('v1.3.2'), version('v1.3.1', { here: 'present' }), version('v1.3.0', { here: 'previous', changelog: '' }), version('v1.2.0')]
  /** Opens the list and one version in it. */
  const look = async (id: string) => {
    await userEvent.click(screen.getByRole('button', { name: 'All versions' }))
    const summary = await screen.findByRole('button', { name: new RegExp(`^${id}`) })
    await userEvent.click(summary)
    return within(summary.parentElement!)
  }

  it('goes back to the version before, without a question', async () => {
    const back = vi.spyOn(api, 'goBackRuntime').mockResolvedValue('v1.3.0')
    const onInstalled = vi.fn().mockResolvedValue(undefined)
    const page = runtimesPage({ onInstalled, catalog: [larpcity] })
    const changed = { ...larpcity, installed: { ...larpcity.installed!, tag: 'v1.3.0' }, previous: 'v1.3.1', stays: true }
    vi.spyOn(api, 'runtimeCatalog').mockResolvedValueOnce([larpcity]).mockResolvedValue([changed])
    render(page)
    await show('LarpCity')
    expect(await screen.findByText('Go back to v1.3.0')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Go back' }))
    expect(back).toHaveBeenCalledWith('larpcity')
    expect(await screen.findByText(/^LarpCity is back on v1\.3\.0\./)).toBeInTheDocument()
    expect(onInstalled).toHaveBeenCalledWith({ id: 'larpcity', tag: 'v1.3.0', unchanged: false }, false)
    expect(await screen.findByRole('checkbox', { name: 'Stay on v1.3.0' })).toBeChecked()
    expect(screen.getByText('Go back to v1.3.1')).toBeInTheDocument()
  })

  it('stays on a version until the user wants updates again', async () => {
    const stay = vi.spyOn(api, 'setRuntimeStays').mockResolvedValue(undefined)
    const page = runtimesPage({ catalog: [larpcity] })
    vi.spyOn(api, 'runtimeCatalog').mockResolvedValueOnce([larpcity]).mockResolvedValueOnce([{ ...larpcity, stays: true }]).mockResolvedValue([larpcity])
    render(page)
    await show('LarpCity')
    await userEvent.click(await screen.findByRole('checkbox', { name: 'Stay on v1.3.1' }))
    expect(stay).toHaveBeenLastCalledWith('larpcity', true)
    expect(await screen.findByText('LarpCity stays on v1.3.1.')).toBeInTheDocument()
    await waitFor(() => expect(screen.getByRole('checkbox', { name: 'Stay on v1.3.1' })).toBeChecked())
    await userEvent.click(screen.getByRole('checkbox', { name: 'Stay on v1.3.1' }))
    expect(stay).toHaveBeenLastCalledWith('larpcity', false)
    expect(await screen.findByText('LarpCity gets updates again.')).toBeInTheDocument()
  })

  it('asks the project for its versions only when they are opened, and installs the chosen one', async () => {
    const ask = vi.spyOn(api, 'runtimeVersions').mockResolvedValue(versions)
    const install = vi.spyOn(api, 'installRuntime').mockResolvedValue({ id: 'larpcity', tag: 'v1.2.0', unchanged: false })
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    render(runtimesPage({ catalog: [larpcity] }))
    await show('LarpCity')
    await screen.findByText('Go back to v1.3.0')
    expect(ask).not.toHaveBeenCalled()

    const old = await look('v1.2.0')
    expect(ask).toHaveBeenCalledExactlyOnceWith('larpcity')
    expect(old.getByText('Notes of v1.2.0')).toBeInTheDocument()
    expect(old.getByText(/1\.00 GiB to download\. After that you stay on it/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /^v1\.4-rc\.1.*pre-release$/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /^v1\.3\.1.*Installed$/ })).toBeInTheDocument()
    await userEvent.click(old.getByRole('button', { name: 'Install v1.2.0' }))
    expect(install).toHaveBeenLastCalledWith('larpcity', larpcity.url, false, undefined, 'v1.2.0', true)
    expect(await screen.findByText('LarpCity v1.2.0 is installed. You stay on it until you want updates again.')).toBeInTheDocument()
  })

  it('takes the newest version as an ordinary update', async () => {
    vi.spyOn(api, 'runtimeVersions').mockResolvedValue(versions)
    const install = vi.spyOn(api, 'installRuntime').mockResolvedValue({ id: 'larpcity', tag: 'v1.3.2', unchanged: false })
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    render(runtimesPage({ catalog: [larpcity] }))
    await show('LarpCity')
    await screen.findByText('Go back to v1.3.0')
    const newest = await look('v1.3.2')
    expect(newest.getByText(/It replaces the version you have/)).toBeInTheDocument()
    await userEvent.click(newest.getByRole('button', { name: 'Install v1.3.2' }))
    expect(install).toHaveBeenLastCalledWith('larpcity', larpcity.url, false, undefined, 'v1.3.2', false)
    expect(await screen.findByText('LarpCity v1.3.2 is installed.')).toBeInTheDocument()
  })

  it('says why the versions cannot be shown and tries again', async () => {
    vi.spyOn(api, 'runtimeVersions').mockRejectedValueOnce('git.larpcity.xyz did not answer').mockResolvedValue(versions)
    render(runtimesPage({ catalog: [larpcity] }))
    await show('LarpCity')
    await screen.findByText('Go back to v1.3.0')
    await userEvent.click(screen.getByRole('button', { name: 'All versions' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('did not answer')
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByRole('button', { name: /^v1\.2\.0/ })).toBeInTheDocument()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('deletes the version before', async () => {
    const remove = vi.spyOn(api, 'removePreviousVersion').mockResolvedValue(2 * 1024 ** 3)
    render(runtimesPage({ catalog: [larpcity] }))
    await show('LarpCity')
    await pick('More about LarpCity', 'Delete LarpCity v1.3.0')
    expect(remove).toHaveBeenCalledWith('larpcity')
    expect(await screen.findByText('Deleted LarpCity v1.3.0 and freed 2.00 GiB.')).toBeInTheDocument()
  })

  it('offers only the way back for a project that ended', async () => {
    render(runtimesPage({ catalog: [{ ...larpcity, retired: 'Its developer ended the project.' }] }))
    await show('LarpCity')
    expect(await screen.findByRole('button', { name: 'Go back' })).toBeInTheDocument()
    expect(screen.queryByRole('checkbox')).toBeNull()
    expect(screen.queryByRole('button', { name: 'All versions' })).toBeNull()
  })
})

describe('Removing a runtime of your own', () => {
  const mine = { ...runtime, id: 'mine', name: 'My build', trust: 'user' as const, root: '/srv/My build', removal: { folderStays: null } }
  const page = (own: Partial<typeof mine> | { removal: { folderStays: string } } = {}, more: Overrides & { catalog?: CatalogRuntime[] } = {}) =>
    runtimesPage({ ...more, setup: makeSetup({ runtimes: [{ ...mine, ...own }], prefs: { selected: 'mine', settings: {} } }) })

  it('forgets it and leaves its folder alone after asking', async () => {
    const refresh = vi.fn()
    const remove = vi.spyOn(api, 'removeRuntime').mockResolvedValue(null)
    render(page({}, { refresh }))
    await pick('More about My build', 'Remove My build from Pierhead')
    const question = screen.getByRole('alertdialog', { name: 'Remove My build from Pierhead?' })
    expect(question).toHaveTextContent(/Its folder stays as it is, with its saves: \/srv\/My build/)
    expect(question).toHaveTextContent(/deletes its mod profiles/)
    expect(remove).not.toHaveBeenCalled()
    await userEvent.click(within(question).getByRole('button', { name: 'Remove' }))
    expect(remove).toHaveBeenCalledWith('mine', '/srv/My build', false)
    expect(await screen.findByText('My build was removed from Pierhead.')).toBeInTheDocument()
    expect(refresh).toHaveBeenCalled()
  })

  it('moves its folder to the trash, and names the copy that is used now', async () => {
    const remove = vi.spyOn(api, 'removeRuntime').mockResolvedValue('/srv/Other copy')
    render(page())
    await pick('More about My build', 'Delete My build')
    const question = screen.getByRole('alertdialog', { name: 'Move My build to the trash?' })
    expect(question).toHaveTextContent(/whole folder goes to the trash, with the saves and settings in it: \/srv\/My build/)
    await userEvent.click(within(question).getByRole('button', { name: 'Move to the trash' }))
    expect(remove).toHaveBeenCalledWith('mine', '/srv/My build', true)
    expect(await screen.findByText('My build was moved to the trash. Your copy in /srv/Other copy is used now.')).toBeInTheDocument()
  })

  it('says why a folder with the game in it can only be left there', async () => {
    render(page({ removal: { folderStays: 'Its folder also holds the game, so it stays.' } }))
    await userEvent.click(screen.getByRole('button', { name: 'More about My build' }))
    const entry = screen.getByRole('menuitem', { name: 'Delete My build' })
    expect(entry).toBeDisabled()
    expect(entry).toHaveAccessibleDescription('Its folder also holds the game, so it stays.')
    expect(screen.getByRole('menuitem', { name: 'Remove My build from Pierhead' })).toBeEnabled()
  })

  it('adds a removed one again', async () => {
    const restore = vi.fn()
    const removed = { runtimeId: 'cnf-v118', name: 'CNF v118', root: '/srv/Games' }
    render(runtimesPage({ restore, setup: makeSetup({ removed: [removed] }) }))
    await userEvent.click(screen.getByRole('button', { name: 'Use one from a folder' }))
    expect(screen.getByText('/srv/Games')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Add CNF v118 again' }))
    expect(restore).toHaveBeenCalledWith(removed)
  })
})

describe('Runtime cards', () => {
  it('asks nothing for a trusted build and has no trust to manage', () => {
    render(runtimesPage({ setup: makeSetup({ runtimes: [{ ...runtime, trust: 'user', hashMismatch: true, accepted: true }] }) }))
    expect(screen.getByText(/You trusted this build/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Accept|trust/i })).toBeNull()
  })

  it('leaves a changed executable to Play instead of offering an accept button', async () => {
    render(runtimesPage({ setup: makeSetup({ runtimes: [{ ...runtime, trust: 'user', hashMismatch: true, needsAcceptance: true, wrapperChanged: true, launchIssue: 'Changed' }] }) }))
    expect(screen.getByText(/Its files changed since you trusted it/)).toBeInTheDocument()
    expect(await entry(runtime.name)).toHaveTextContent('Changed')
    expect(screen.getByText(/Play asks once before it runs/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Accept/ })).toBeNull()
  })

  it('says where an installed runtime came from and links to what matters', async () => {
    const open = vi.fn()
    const folder = vi.spyOn(api, 'openRuntimeFolder').mockResolvedValue(undefined)
    const installed = {
      ...runtime, id: 'larpcity', name: 'LarpCity', trust: 'user' as const, accepted: true, version: 'v1.3.1',
      provenance: 'Installed by VI Launcher from https://github.com/larpcity/larp/releases/tag/v1.3.1, larp.zip, SHA-256 abc',
      upstream: 'https://github.com/larpcity/larp',
    }
    render(runtimesPage({ setup: makeSetup({ runtimes: [installed], prefs: { selected: 'larpcity', settings: {} } }), open }))
    const card = screen.getByRole('article', { name: 'LarpCity' })
    expect(within(card).getByText(/^In use and ready/)).toBeInTheDocument()
    expect(within(card).getByRole('link', { name: /What is new in/ })).toHaveAttribute('href', 'https://github.com/larpcity/larp/releases/tag/v1.3.1')
    expect(within(card).getByRole('link', { name: 'github.com/larpcity/larp' })).toHaveAttribute('href', 'https://github.com/larpcity/larp')
    await userEvent.click(within(card).getByRole('button', { name: /Graphics/ }))
    expect(open).toHaveBeenCalledWith('Graphics')
    await pick(/^More about/, 'Open folder')
    expect(folder).toHaveBeenCalledWith('larpcity')
    const web = vi.spyOn(api, 'openWebLink').mockResolvedValue(undefined)
    await userEvent.click(within(card).getByRole('link', { name: 'github.com/larpcity/larp' }))
    expect(web).toHaveBeenCalledWith('https://github.com/larpcity/larp')
  })

  it('says a runtime was built from source', () => {
    const built = {
      ...runtime, id: 'vodka', name: 'VODKA', trust: 'user' as const, accepted: true, version: 'v0.7.6',
      provenance: 'Built by VI Launcher from https://github.com/skuza-oss/vodka at v0.7.6 (v0.7.6 @ 0123456789ab)',
      upstream: 'https://github.com/skuza-oss/vodka',
    }
    render(runtimesPage({ setup: makeSetup({ runtimes: [built] }) }))
    const card = screen.getByRole('article', { name: 'VODKA' })
    expect(within(card).getByText(/built from source here/)).toHaveTextContent('github.com/skuza-oss/vodka')
    expect(within(card).getByRole('link', { name: /What is new in/ })).toHaveAttribute('href', 'https://github.com/skuza-oss/vodka/releases/tag/v0.7.6')
  })

  it('shows why a runtime cannot launch', () => {
    render(runtimesPage({ setup: makeSetup({ runtimes: [{ ...runtime, launchIssue: 'Executable missing' }] }) }))
    expect(screen.getByRole('alert')).toHaveTextContent('Executable missing')
  })
})

describe('Missing selected installation on the runtime card', () => {
  it('explains the fallback on the card', () => {
    render(runtimesPage({ setup: makeSetup({ missingActive: [{ runtimeId: runtime.id, root: '/srv/games/b', using: '/srv/Games' }] }) }))
    expect(screen.getByText(/The selected installation at \/srv\/games\/b was not found/)).toBeInTheDocument()
  })
})

describe('Missing installations', () => {
  it('forgets a missing installation only after confirmation', async () => {
    const forget = vi.spyOn(api, 'forgetMissingInstallation').mockResolvedValue(undefined)
    const refresh = vi.fn()
    const setup = makeSetup({
      detached: [{ installationId: 'cnf-v130-import.00000000000000dd', runtimeId: 'cnf-v130-import', root: '/srv/games/alt', backups: 0, accepted: false }],
    })
    render(runtimesPage({ setup, refresh }))
    await show('Missing installations')

    await userEvent.click(screen.getByRole('button', { name: 'Forget' }))
    expect(screen.getByText(/Backups and files are kept/)).toBeInTheDocument()
    expect(forget).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Confirm forget' }))
    expect(forget).toHaveBeenCalledWith('cnf-v130-import.00000000000000dd')
    expect(await screen.findByText(/Installation forgotten/)).toBeInTheDocument()
    expect(refresh).toHaveBeenCalled()
  })

  it('relocates a missing installation only to one of the same runtime', async () => {
    const relocate = vi.spyOn(api, 'relocateInstallation').mockResolvedValue(false)
    const refresh = vi.fn()
    const setup = makeSetup({
      installations: [
        { installationId: `${runtime.id}.00000000000000aa`, runtimeId: runtime.id, version: '1', root: '/srv/games/moved', source: 'reviewed', active: true },
        { installationId: 'other.00000000000000bb', runtimeId: 'other', version: '1', root: '/srv/games/other', source: 'reviewed', active: true },
      ],
      detached: [{ installationId: `${runtime.id}.00000000000000cc`, runtimeId: runtime.id, root: '/srv/games/old', backups: 2, accepted: true }],
    })
    render(runtimesPage({ setup, refresh }))
    await show('Missing installations')

    expect(screen.getByText(/2 backups, trusted/)).toBeInTheDocument()
    const target = screen.getByLabelText('New location of /srv/games/old')
    expect(await optionsOf(target)).toEqual(['/srv/games/moved'])
    await choose(target, '/srv/games/moved')
    await userEvent.click(screen.getByRole('button', { name: 'Relocate' }))
    expect(relocate).toHaveBeenCalledWith(`${runtime.id}.00000000000000cc`, `${runtime.id}.00000000000000aa`)
    expect(await screen.findByText(/Play asks before it runs it/)).toBeInTheDocument()
    expect(refresh).toHaveBeenCalled()
  })

  it('keeps the relocation result once the last missing installation is resolved', async () => {
    vi.spyOn(api, 'relocateInstallation').mockResolvedValue(true)
    const installations = [
      { installationId: `${runtime.id}.00000000000000aa`, runtimeId: runtime.id, version: '1', root: '/srv/games/moved', source: 'reviewed' as const, active: true },
    ]
    const before = makeSetup({
      installations,
      detached: [{ installationId: `${runtime.id}.00000000000000cc`, runtimeId: runtime.id, root: '/srv/games/old', backups: 0, accepted: true }],
    })
    const after = makeSetup({ installations, detached: [] })
    const view = render(runtimesPage({ setup: before, refresh: () => view.rerender(runtimesPage({ setup: after })) }))
    await show('Missing installations')

    await choose(screen.getByLabelText('New location of /srv/games/old'), '/srv/games/moved')
    await userEvent.click(screen.getByRole('button', { name: 'Relocate' }))

    expect(await screen.findByText('Nothing is missing now')).toBeInTheDocument()
    expect(screen.getByText(/trust were kept/)).toBeInTheDocument()
  })
})

describe('Shortcuts of a runtime', () => {
  it('adds it to the desktop menu and to Steam, and removes it again', async () => {
    const shortcuts = { menu: false, steam: false as boolean | null, steamNote: null as string | null }
    vi.spyOn(api, 'shortcuts').mockImplementation(async () => ({ ...shortcuts }))
    const menu = vi.spyOn(api, 'setMenuEntry').mockImplementation(async (_, wanted) => { shortcuts.menu = wanted })
    const add = vi.spyOn(api, 'addToSteam').mockImplementation(async () => { shortcuts.steam = true })
    const remove = vi.spyOn(api, 'removeFromSteam').mockImplementation(async () => { shortcuts.steam = false })
    render(runtimesPage())
    const more = `More about ${runtime.name}`
    await waitFor(() => expect(api.shortcuts).toHaveBeenCalled())
    await pick(more, `Add ${runtime.name} to the desktop menu`)
    expect(menu).toHaveBeenLastCalledWith(runtime.id, true)
    await pick(more, `Remove ${runtime.name} from the desktop menu`)
    expect(menu).toHaveBeenLastCalledWith(runtime.id, false)
    await pick(more, `Add ${runtime.name} to Steam`)
    await waitFor(() => expect(add).toHaveBeenCalledWith(runtime.id, art))
    await pick(more, `Remove ${runtime.name} from Steam`)
    expect(remove).toHaveBeenCalledWith(runtime.id)
  })

  it('says why Steam cannot start it, and nothing without Steam', async () => {
    const shortcuts = vi.spyOn(api, 'shortcuts').mockResolvedValue({ menu: false, steam: null, steamNote: 'Your Steam runs in a sandbox.' })
    const { unmount } = render(runtimesPage())
    await waitFor(() => expect(shortcuts).toHaveBeenCalled())
    await userEvent.click(screen.getByRole('button', { name: `More about ${runtime.name}` }))
    expect(await screen.findByRole('menuitem', { name: /^Add to Steam/ })).toBeDisabled()
    unmount()
    shortcuts.mockResolvedValue({ menu: false, steam: null, steamNote: null })
    render(runtimesPage())
    await waitFor(() => expect(shortcuts).toHaveBeenCalledTimes(2))
    await userEvent.click(screen.getByRole('button', { name: `More about ${runtime.name}` }))
    expect(await screen.findByRole('menuitem', { name: /to the desktop menu/ })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: /Steam/ })).toBeNull()
  })
})
