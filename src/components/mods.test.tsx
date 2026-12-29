import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useState } from 'react'
import { useModInstalls } from './mod-browser'
import { ModsPage } from './mods'
import { modsApi, type Availability, type Installed, type ModsView, type Offer, type OfferStep, type PreviewView, type ProfileView, type SetOffer, type VersionView } from '@/lib/mods'
import { pickPath } from '@/lib/picker'
import { choose, optionsOf, pick } from '@/test/menus'

vi.mock('@/lib/picker', () => ({ pickPath: vi.fn() }))

const INSTALLATION = 'cnf-v124-amd.037de6c51b5e8012'
const OVERLAY = 'a'.repeat(64)
const OVERLAY_2 = 'c'.repeat(64)
const HUD = 'b'.repeat(64)

const version = (digest: string, overrides: Partial<VersionView> = {}): VersionView => ({
  digest, name: 'Overlay', version: '1.0', source: { kind: 'folder', name: 'overlay' }, importedAt: 1_765_000_000,
  totalBytes: 4096, files: 2, plugins: ['overlay.asi'], dataFiles: 1, manifest: null, usedBy: [], ...overrides,
})

const profile = (overrides: Partial<ProfileView> = {}): ProfileView => ({
  id: 'default', name: 'Default', created: 1_765_000_000, updated: 1_765_000_000,
  mods: [
    { id: 'overlay', digest: OVERLAY, enabled: true, name: 'Overlay', version: '1.0', consent: 'required', declaration: 'thisRelease', plugins: ['overlay.asi'], missing: false, newer: null, settings: [], previous: null, locked: false },
    { id: 'hud', digest: HUD, enabled: false, name: 'HUD', version: null, consent: 'changedSinceConsent', declaration: 'silent', plugins: ['hud.dll'], missing: false, newer: null, settings: [], previous: null, locked: false },
  ],
  plan: {
    issues: [
      { kind: 'capabilityUnavailable', blocking: true },
      { kind: 'fileCollision', path: 'shared/config.ini', mods: ['hud', 'overlay'], winner: null, blocking: true },
    ],
    loadOrder: [{ file: 'hud.dll', modId: 'hud' }, { file: 'overlay.asi', modId: 'overlay' }],
    staged: 3,
    deployable: false,
  },
  deployment: null,
  deploymentProblem: null,
  ...overrides,
})

function makeView(overrides: Partial<ModsView> = {}, supported = false): ModsView {
  return {
    problem: null,
    installations: [{
      installationId: INSTALLATION, runtimeId: 'cnf-v124-amd', name: 'CNF v1.2.4', version: '1.2.4-amd', root: '/srv/synthetic/cnf',
      active: true, supported, profiles: 1,
      availability: supported
        ? { state: 'available', contract: { adapterId: 'cnf-v124-amd', release: '1.2.4-amd', asiHosts: [], requiresConsent: true } }
        : { state: 'loaderDisabled', reason: 'This build can load .dll/.asi mods, but its reviewed launch wrapper disables them (LARP_NO_MODS=1).' },
    }],
    detached: [],
    installation: INSTALLATION,
    library: [
      { id: 'overlay', name: 'Overlay', versions: [version(OVERLAY, { usedBy: [{ installationId: INSTALLATION, profile: 'Default', detached: false }] })] },
      { id: 'hud', name: 'HUD', versions: [version(HUD, { name: 'HUD', version: null, plugins: ['hud.dll'], usedBy: [{ installationId: INSTALLATION, profile: 'Default', detached: false }] })] },
    ],
    profiles: { installationId: INSTALLATION, supported, selected: null, profiles: [profile()] },
    ...overrides,
  }
}

const preview: PreviewView = {
  source: { kind: 'folder', name: 'Example Overlay' }, packageRoot: '', proposedId: 'example-overlay', idEditable: true,
  digest: 'd'.repeat(64), totalBytes: 2048,
  files: [{ path: 'overlay.asi', size: 1024, class: 'nativePlugin' }, { path: 'overlay/config.ini', size: 1024, class: 'data' }],
  problems: [], manifest: null, existing: null, otherVersions: [], importable: true,
}

const run = async (action: () => Promise<void>) => { await action() }

/** The app holds the one install that can run. */
function Page({ running = false }: { running?: boolean }) {
  const [said, setSaid] = useState('')
  const installs = useModInstalls({ say: setSaid, onInstalled: async () => true })
  return <><ModsPage pending={false} running={running} installs={installs} run={run} say={setSaid} /><p data-testid="said">{said}</p></>
}

function renderPage(view: ModsView, props: { running?: boolean } = {}) {
  const state = vi.spyOn(modsApi, 'state').mockResolvedValue(view)
  render(<Page running={props.running} />)
  return state
}

beforeEach(() => {
  vi.restoreAllMocks()
  vi.spyOn(modsApi, 'catalogue').mockResolvedValue({ list: 'windows', generated: null, mods: [], unavailable: null })
  vi.spyOn(modsApi, 'refreshCatalogue').mockResolvedValue(false)
  vi.spyOn(modsApi, 'updates').mockResolvedValue([])
})

const installed = (overrides: Partial<Installed> = {}): Installed => ({ name: 'my-overlay', profile: 'Default', enabled: true, issues: [], kept: false, ...overrides })

describe('Mods page on an unsupported installation', () => {
  it('says once why mods do not load and that Play starts without them', async () => {
    renderPage(makeView())
    expect(await screen.findByText(/Mods are switched off for this runtime/)).toBeInTheDocument()
    expect(screen.getAllByText(/LARP_NO_MODS=1/)).toHaveLength(1)
    expect(screen.getByText(/Play starts without them/)).toBeInTheDocument()
    const mods = screen.getByRole('region', { name: 'Your mods' })
    expect(within(mods).getByText('Organize only')).toBeInTheDocument()
    // Deployment is automatic; there is nothing to deploy, verify or roll back.
    for (const name of ['Deploy', 'Roll back', 'Remove deployment']) {
      expect(screen.queryByRole('button', { name })).not.toBeInTheDocument()
    }
    expect(screen.getByLabelText('Mod profile')).toBeDisabled()
  })

  it('lists what needs attention and the load order', async () => {
    renderPage(makeView())
    const attention = await screen.findByRole('region', { name: 'Needs attention' })
    expect(within(attention).getByText(/shared\/config.ini is supplied by HUD and Overlay/)).toBeInTheDocument()
    expect(within(attention).queryByText(/This installation cannot load mods/)).not.toBeInTheDocument()
    expect(screen.getByText('1. hud.dll, 2. overlay.asi')).toBeInTheDocument()
    // Only unusual compatibility declarations are mentioned.
    expect(screen.queryByText(/Declared for this release/)).not.toBeInTheDocument()
  })

  it('lets the user enable, resolve, organize profiles and remove mods', async () => {
    renderPage(makeView())
    const edit = vi.spyOn(modsApi, 'edit').mockResolvedValue(undefined)
    await userEvent.click(await screen.findByLabelText('Enable HUD'))
    expect(edit).toHaveBeenCalledWith(INSTALLATION, { action: 'setEnabled', profile: 'default', modId: 'hud', enabled: true })
    await choose(screen.getByLabelText('Winner for shared/config.ini'), 'Overlay')
    expect(edit).toHaveBeenCalledWith(INSTALLATION, { action: 'resolve', profile: 'default', path: 'shared/config.ini', winner: 'overlay' })
    await userEvent.type(screen.getByLabelText('New profile name'), 'Night Run')
    await userEvent.click(screen.getByRole('button', { name: /Create/ }))
    expect(edit).toHaveBeenCalledWith(INSTALLATION, { action: 'createProfile', profile: 'night-run', name: 'Night Run' })
    await userEvent.click(screen.getByRole('button', { name: 'Remove HUD' }))
    expect(edit).toHaveBeenCalledWith(INSTALLATION, { action: 'removeMod', profile: 'default', modId: 'hud' })
  })

  it('disables every change while a session runs', async () => {
    renderPage(makeView(), { running: true })
    expect(await screen.findByText(/A session is running/)).toBeInTheDocument()
    expect(screen.getByLabelText('Enable HUD')).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Add a mod' })).toBeDisabled()
  })
})

describe('Install', () => {
  const previewFolder = async () => {
    const previewCall = vi.spyOn(modsApi, 'preview').mockResolvedValue(preview)
    vi.mocked(pickPath).mockResolvedValue('/srv/mods/Example Overlay')
    await pick('Add a mod', 'From a folder…')
    await waitFor(() => expect(previewCall).toHaveBeenCalledWith('/srv/mods/Example Overlay', 'folder'))
    expect(pickPath).toHaveBeenCalledWith(expect.objectContaining({ kind: 'directory' }))
    return screen.findByRole('region', { name: 'Import preview' })
  }

  it('installs a previewed folder and allows its code only when ticked', async () => {
    const state = renderPage(makeView({}, true))
    const install = vi.spyOn(modsApi, 'install').mockResolvedValue(installed())
    const panel = await previewFolder()
    expect(within(panel).getByText('overlay.asi')).toBeInTheDocument()
    expect(within(panel).getByText(/Plugin \(runs code\)/)).toBeInTheDocument()
    expect(within(panel).getByRole('button', { name: 'Install' })).toBeDisabled()
    const id = within(panel).getByLabelText('Mod id')
    await userEvent.clear(id)
    await userEvent.type(id, 'my-overlay')
    await userEvent.click(within(panel).getByRole('checkbox'))
    await userEvent.click(within(panel).getByRole('button', { name: 'Install' }))
    expect(install).toHaveBeenCalledWith({
      path: '/srv/mods/Example Overlay', kind: 'folder', digest: preview.digest, id: 'my-overlay', installation: INSTALLATION, allowCode: true,
    })
    await waitFor(() => expect(state).toHaveBeenCalledTimes(2))
    expect(screen.queryByRole('region', { name: 'Import preview' })).not.toBeInTheDocument()
    expect(screen.getByText('my-overlay is installed and enabled. Play loads it next time.')).toBeInTheDocument()
  })

  it('explains why an installed mod stays disabled', async () => {
    renderPage(makeView({}, true))
    const install = vi.spyOn(modsApi, 'install').mockResolvedValue(installed({
      enabled: false, issues: [{ kind: 'missingDependency', id: 'example-overlay', requires: 'loader', installedButDisabled: false, blocking: true }],
    }))
    const panel = await previewFolder()
    await userEvent.click(within(panel).getByRole('checkbox', { name: /run code/ }))
    await userEvent.click(within(panel).getByRole('button', { name: 'Install' }))
    expect(install).toHaveBeenCalledWith(expect.objectContaining({ allowCode: true }))
    expect(await screen.findByText(/my-overlay is installed but stays disabled: example-overlay requires loader/)).toBeInTheDocument()
  })

  it('only imports into the library while no runtime is found', async () => {
    renderPage(makeView({ installations: [], installation: null, profiles: null }))
    const install = vi.spyOn(modsApi, 'install').mockResolvedValue(installed({ profile: null, enabled: false }))
    const panel = await previewFolder()
    expect(within(panel).queryByRole('checkbox')).not.toBeInTheDocument()
    await userEvent.click(within(panel).getByRole('button', { name: 'Import to library' }))
    expect(install).toHaveBeenCalledWith(expect.objectContaining({ installation: null, allowCode: false }))
    expect(await screen.findByText('my-overlay was added to the library.')).toBeInTheDocument()
  })

  it('previews archives and refuses packages with problems', async () => {
    renderPage(makeView())
    const rejected: PreviewView = {
      ...preview, source: { kind: 'archive', name: 'bad.zip' }, importable: false,
      problems: [{ kind: 'rejectedFile', path: 'setup.exe', class: 'installer' }, { kind: 'notX64Plugin', path: 'old.asi', detail: 'A 32-bit DLL' }],
    }
    const previewCall = vi.spyOn(modsApi, 'preview').mockResolvedValue(rejected)
    vi.mocked(pickPath).mockResolvedValue('/srv/mods/bad.zip')
    await pick('Add a mod', 'From an archive…')
    await waitFor(() => expect(previewCall).toHaveBeenCalledWith('/srv/mods/bad.zip', 'archive'))
    expect(pickPath).toHaveBeenCalledWith(expect.objectContaining({ kind: 'archive' }))
    expect(await screen.findByText(/setup.exe is an installer or script/)).toBeInTheDocument()
    expect(screen.getByText(/old.asi: A 32-bit DLL/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Install' })).toBeDisabled()
    expect(screen.queryByRole('checkbox', { name: /run code/ })).not.toBeInTheDocument()
  })
})

describe('Execution consent', () => {
  it('grants exactly the reviewed identity', async () => {
    renderPage(makeView())
    vi.spyOn(modsApi, 'consentRequest').mockResolvedValue({
      identity: 'e'.repeat(64), state: 'required',
      subject: { modId: 'overlay', name: 'Overlay', digest: OVERLAY, codeFiles: [{ path: 'overlay.asi', sha256: 'f'.repeat(64), machine: 0x8664 }], declared: null },
    })
    const grant = vi.spyOn(modsApi, 'grantConsent').mockResolvedValue(undefined)
    await userEvent.click(await screen.findByRole('button', { name: 'Review code: Overlay' }))
    const dialog = await screen.findByRole('dialog', { name: 'Allow native code' })
    expect(within(dialog).getByText('overlay.asi')).toBeInTheDocument()
    expect(within(dialog).getByText(/x64/)).toBeInTheDocument()
    expect(within(dialog).getByText(/nothing runs now/)).toBeInTheDocument()
    expect(within(dialog).getByText(/author and version are unknown/)).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Allow this version' }))
    expect(grant).toHaveBeenCalledWith(INSTALLATION, OVERLAY, 'e'.repeat(64))
  })

  it('identifies VISE code as Luau in the consent dialog', async () => {
    renderPage(makeView())
    vi.spyOn(modsApi, 'consentRequest').mockResolvedValue({
      identity: 'e'.repeat(64), state: 'required',
      subject: { modId: 'overlay', name: 'Overlay', digest: OVERLAY, codeFiles: [{ path: 'vise/scripts/overlay.luau', sha256: 'f'.repeat(64), machine: null }], declared: null },
    })
    await userEvent.click(await screen.findByRole('button', { name: 'Review code: Overlay' }))
    const dialog = await screen.findByRole('dialog', { name: 'Allow VISE scripts' })
    expect(dialog).toHaveTextContent('Luau')
    expect(dialog).not.toHaveTextContent('unknown machine')
  })

  it('asks again after a change', async () => {
    renderPage(makeView())
    vi.spyOn(modsApi, 'consentRequest').mockResolvedValueOnce({
      identity: 'e'.repeat(64), state: 'changedSinceConsent',
      subject: { modId: 'hud', name: 'HUD', digest: HUD, codeFiles: [{ path: 'hud.dll', sha256: 'f'.repeat(64), machine: 0x8664 }], declared: null },
    })
    await userEvent.click(await screen.findByRole('button', { name: 'Changed, review again: HUD' }))
    const dialog = await screen.findByRole('dialog', { name: 'Allow native code' })
    expect(within(dialog).getByText(/does not carry over/)).toBeInTheDocument()
  })
})

describe('A supported installation', () => {
  const ready = profile({
    plan: { issues: [], loadOrder: [{ file: 'overlay.asi', modId: 'overlay' }], staged: 1, deployable: true },
    deployment: {
      version: 1, installation: INSTALLATION, profile: 'default',
      current: { name: 'g000002', digest: '1'.repeat(64), mods: [{ id: 'overlay', digest: OVERLAY }], files: 1, created: 1_765_000_100 },
      previous: null,
    },
  })

  it('shows that the mods are ready and lets Play use another profile', async () => {
    const night = profile({ id: 'night', name: 'Night', mods: [] })
    renderPage(makeView({ profiles: { installationId: INSTALLATION, supported: true, selected: 'default', profiles: [ready, night] } }, true))
    const mods = await screen.findByRole('region', { name: 'Your mods' })
    expect(within(mods).getByText('Ready for Play')).toBeInTheDocument()
    expect(within(mods).getByText(/Profile Default, for .*\. Play loads the ones that are on, with their own saves\./)).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Needs attention' })).not.toBeInTheDocument()
    expect(screen.getByText(/1 file, .*Rebuilt automatically when the enabled mods change/)).toBeInTheDocument()
    const edit = vi.spyOn(modsApi, 'edit').mockResolvedValue(undefined)
    await choose(screen.getByLabelText('Mod profile'), 'Night')
    expect(edit).toHaveBeenCalledWith(INSTALLATION, { action: 'select', profile: 'night' })
  })

  it('keeps profiles outside Advanced', async () => {
    renderPage(makeView({}, true))
    const panel = await screen.findByRole('region', { name: 'Mod profiles' })
    expect(panel.closest('details')).toBeNull()
    expect(within(panel).getByLabelText('Mod profile')).toBeInTheDocument()
    expect(within(panel).getByLabelText('New profile name')).toBeInTheDocument()
  })

  it('says when a runtime loads mods itself with its own modded state', async () => {
    const view = makeView({}, true)
    view.installations[0].availability = { state: 'available', contract: { adapterId: 'larpcity', release: '1.3.1', asiHosts: ['vicehook.dll'], requiresConsent: true, mechanism: 'runtime-declared' } }
    renderPage(view)
    const mods = await screen.findByRole('region', { name: 'Your mods' })
    expect(within(mods).getByText(/with their own saves and settings\./)).toBeInTheDocument()
    expect(screen.queryByText(/Organize only/)).not.toBeInTheDocument()
  })

  const nativeMods: Availability = { state: 'available', contract: {
    adapterId: 'cnf-stable-4', release: 'stable-4', asiHosts: [], requiresConsent: true, mechanism: 'runtime-declared',
    formats: ['so'], layout: 'packages', modded: { state: { winePrefix: 'not-used' } },
  } }

  it('opens the folder a native mod keeps its files in', async () => {
    const [overlay, hud] = profile().mods
    const view = makeView({ profiles: { installationId: INSTALLATION, supported: true, selected: null, profiles: [profile({ mods: [{ ...overlay, settings: ['overlay/'] }, hud] })] } }, true)
    view.installations[0].availability = nativeMods
    renderPage(view)
    const open = vi.spyOn(modsApi, 'openSettings').mockResolvedValue()
    await userEvent.click(await screen.findByRole('button', { name: 'its own folder' }))
    expect(open).toHaveBeenCalledExactlyOnceWith(INSTALLATION, 'default', 'overlay', 'overlay/')
    expect(screen.getAllByText(/Files in/)).toHaveLength(1)
  })

  it('names no Wine prefix for a native Linux runtime that loads .so packages', async () => {
    const view = makeView({}, true)
    view.installations[0].availability = nativeMods
    renderPage(view)
    const mods = await screen.findByRole('region', { name: 'Your mods' })
    expect(within(mods).getByText(/with their own saves and settings\./)).toBeInTheDocument()
    expect(within(mods).queryByText(/Wine prefix/)).not.toBeInTheDocument()
  })

  it('opens the settings files of a mod', async () => {
    const [overlay, hud] = profile().mods
    const mods = [{ ...overlay, settings: ['overlay.ini', 'overlay/skins/'] }, hud]
    renderPage(makeView({ profiles: { installationId: INSTALLATION, supported: true, selected: null, profiles: [profile({ mods })] } }, true))
    const open = vi.spyOn(modsApi, 'openSettings').mockResolvedValueOnce().mockRejectedValueOnce('No opener was found.')
    await userEvent.click(await screen.findByRole('button', { name: 'overlay.ini' }))
    expect(open).toHaveBeenLastCalledWith(INSTALLATION, 'default', 'overlay', 'overlay.ini')
    await userEvent.click(screen.getByRole('button', { name: 'skins' }))
    expect(open).toHaveBeenLastCalledWith(INSTALLATION, 'default', 'overlay', 'overlay/skins/')
    expect(await screen.findByText('No opener was found.')).toBeInTheDocument()
    expect(screen.getAllByText(/^Settings in/)).toHaveLength(1)
  })

  it('has no note about a mod that says nothing about the runtime, except under its name', async () => {
    const silent = profile({ plan: { ...ready.plan, issues: [{ kind: 'unknownCompatibility', id: 'hud', declaration: 'silent', blocking: false }] } })
    renderPage(makeView({ profiles: { installationId: INSTALLATION, supported: true, selected: null, profiles: [silent] } }, true))
    expect(await screen.findByText('No compatibility declared')).toBeInTheDocument()
    expect(screen.getByText('hud.dll')).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Needs attention' })).toBeNull()
  })

  it('shows a damaged prepared copy, which the next Play rebuilds', async () => {
    renderPage(makeView({ profiles: { installationId: INSTALLATION, supported: true, selected: null, profiles: [profile({ deploymentProblem: 'The mod deployment record is inconsistent' })] } }, true))
    expect(await screen.findByText('The mod deployment record is inconsistent')).toBeInTheDocument()
    expect(screen.getByText('Rebuilt on next Play')).toBeInTheDocument()
  })
})

describe('Library and installation changes', () => {
  it('tells screen readers that a part is folded away and when it opens', async () => {
    renderPage(makeView())
    const advanced = await screen.findByRole('button', { name: 'Advanced' })
    expect(advanced).toHaveAttribute('aria-expanded', 'false')
    const details = advanced.closest('details')!
    details.open = true
    fireEvent(details, new Event('toggle'))
    expect(advanced).toHaveAttribute('aria-expanded', 'true')
  })

  it('only uninstalls versions nothing uses, after confirmation', async () => {
    const view = makeView()
    view.library.push({ id: 'spare', name: 'Spare', versions: [version('9'.repeat(64), { name: 'Spare', version: '0.1' })] })
    renderPage(view)
    const remove = vi.spyOn(modsApi, 'removeVersion').mockResolvedValue(undefined)
    expect(await screen.findByRole('button', { name: 'Uninstall Overlay 1.0' })).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Uninstall Spare 0.1' }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText(/original folder or archive is not touched/)).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Uninstall' }))
    expect(remove).toHaveBeenCalledWith('9'.repeat(64))
  })

  it('offers newer versions and reports library integrity', async () => {
    const view = makeView()
    view.profiles!.profiles[0].mods[0].newer = OVERLAY_2
    view.library[0].versions.unshift(version(OVERLAY_2, { version: '2.0' }))
    renderPage(view)
    const edit = vi.spyOn(modsApi, 'edit').mockResolvedValue(undefined)
    vi.spyOn(modsApi, 'verifyLibrary').mockResolvedValue([{ digest: HUD, id: 'hud', problem: 'modified' }])
    await userEvent.click(await screen.findByRole('button', { name: 'Update Overlay' }))
    expect(edit).toHaveBeenCalledWith(INSTALLATION, { action: 'updateMod', profile: 'default', digest: OVERLAY_2 })
    await userEvent.click(screen.getByRole('button', { name: 'Verify' }))
    expect(await screen.findByText(/1 library version was modified on disk: HUD/)).toBeInTheDocument()
  })

  it('keeps profiles of missing installations and moves them only on request', async () => {
    renderPage(makeView({
      installations: [{ ...makeView().installations[0], profiles: 0 }],
      profiles: { installationId: INSTALLATION, supported: false, selected: null, profiles: [] },
      detached: [{ installationId: 'cnf-v124-amd.00000000000000b0', runtimeId: 'cnf-v124-amd', profiles: ['Old'], enabledMods: 2, consents: 1, root: '/srv/games/moved' }],
    }))
    const adopt = vi.spyOn(modsApi, 'adopt').mockResolvedValue(2)
    expect(await screen.findByText('Profiles of missing installations')).toBeInTheDocument()
    expect(screen.getByText(/never deleted automatically/)).toBeInTheDocument()
    expect(screen.getByText(/^\/srv\/games\/moved, 1 profile, 2 enabled mods, 1 code consent/)).toBeInTheDocument()
    expect(screen.getByText(/delete its profiles here first/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Move here' }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText(/Every mod in them is disabled and all code consent is cleared/)).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Move profiles' }))
    expect(adopt).toHaveBeenCalledWith('cnf-v124-amd.00000000000000b0', INSTALLATION)
  })

  it('reports an unreadable profile document without hiding the library', async () => {
    renderPage(makeView({ problem: 'mod-profiles.json is invalid', profiles: null }))
    expect(await screen.findByText(/Mod profiles cannot be read: mod-profiles.json is invalid/)).toBeInTheDocument()
    expect(screen.getByText('Overlay')).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Your mods' })).not.toBeInTheDocument()
  })
})

describe('Mod sets', () => {
  const LINE = 'vi-mods/1 storm-season@1.5#aaaaaaaaaaaaaaaa overlay@1.0#bbbbbbbbbbbbbbbb'
  const other = { ...makeView({}, true).installations[0], installationId: 'larpcity.00000000000000c0', runtimeId: 'larpcity', name: 'LarpCity', version: '1.3', active: false }
  const step = (id: string, name: string, more: Partial<OfferStep> = {}): OfferStep => ({ id, name, author: 'marlow', homepage: `https://github.com/marlow/${id}`, license: 'MIT', version: '1.6', download: 1024 * 1024, built: false, replaces: null, digest: null, asset: 'a', ...more })
  const offer = (more: Partial<Offer> = {}): Offer => ({ installation: INSTALLATION, id: 'neon', name: '2 mods', identity: 'exactly-this', steps: [step('hook', 'Hookline'), step('storm-season', 'Storm Season')], download: 2 * 1024 * 1024, turnsOff: [{ id: 'hud', name: 'HUD' }], sharedHotkeys: [], missing: null, ...more })
  const set = (more: Partial<SetOffer> = {}): SetOffer => ({ profile: 'Default', offer: offer(), mods: [
    { id: 'storm-season', name: 'Storm Season', version: '1.5', fate: 'install', gets: '1.6' },
    { id: 'overlay', name: 'Overlay', version: '1.0', fate: 'own' },
    { id: 'cats', name: 'Cats', version: '2', fate: 'on', has: '2' },
    { id: 'gone', name: 'gone', version: '1', fate: 'missing', reason: 'It is not in the list of mods.' },
  ], ...more })

  it('shares the mods that are on as one line', async () => {
    renderPage(makeView({}, true))
    vi.spyOn(modsApi, 'share').mockResolvedValue(LINE)
    const writeText = vi.fn().mockResolvedValue(undefined)
    await userEvent.click(await screen.findByRole('button', { name: 'Share these mods' }))
    const panel = await screen.findByRole('region', { name: 'Share your mods' })
    expect(within(panel).getByLabelText('Your list of mods')).toHaveValue(LINE)
    expect(within(panel).getByText('Overlay is from your own files, so others need the file from you.')).toBeInTheDocument()
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await userEvent.click(within(panel).getByRole('button', { name: 'Copy' }))
    expect(writeText).toHaveBeenCalledWith(LINE)
    expect(await within(panel).findByRole('button', { name: 'Copied' })).toBeInTheDocument()
    // There is no other runtime to take them to.
    expect(screen.queryByRole('button', { name: /another runtime/ })).not.toBeInTheDocument()
  })

  it('says what becomes of every mod of a list and installs exactly that', async () => {
    renderPage(makeView({}, true))
    const read = vi.spyOn(modsApi, 'set').mockResolvedValue(set())
    const accept = vi.spyOn(modsApi, 'acceptSet').mockResolvedValue(installed({ name: '2 mods' }))
    await pick('Add a mod', 'From a shared list…')
    const panel = screen.getByRole('region', { name: 'Add a list of mods' })
    expect(within(panel).queryByRole('button', { name: /Install/ })).not.toBeInTheDocument()
    await userEvent.click(within(panel).getByRole('textbox'))
    await userEvent.paste(` ${LINE}\n`)
    const mods = await within(panel).findByRole('group', { name: 'Mods in this list' })
    expect(read).toHaveBeenLastCalledWith(INSTALLATION, LINE)
    expect(mods).toHaveTextContent('Version 1.6 by marlow, 1.0 MiB, the list was made with 1.5')
    expect(mods).toHaveTextContent('It stays off until you allow its code there')
    expect(mods).toHaveTextContent('You have version 2')
    expect(mods).toHaveTextContent('It is not in the list of mods.')
    const effects = within(panel).getByRole('list', { name: 'What this does' })
    expect(effects).toHaveTextContent('Downloads 2.0 MiB in all')
    expect(effects).toHaveTextContent('Also installs Hookline 1.6 by marlow')
    expect(effects).toHaveTextContent('Turns off HUD')
    expect(within(panel).getByText(/only if you trust their authors/)).toBeInTheDocument()
    await userEvent.click(within(panel).getByRole('button', { name: 'Install 2 mods' }))
    expect(accept).toHaveBeenCalledWith(INSTALLATION, LINE, expect.objectContaining({ identity: 'exactly-this' }))
    await waitFor(() => expect(screen.getByTestId('said')).toHaveTextContent('Installed 2 mods for CNF v1.2.4.'))
    expect(screen.queryByRole('region', { name: 'Add a list of mods' })).not.toBeInTheDocument()
  })

  it('says why a line cannot be used', async () => {
    renderPage(makeView({}, true))
    vi.spyOn(modsApi, 'set').mockRejectedValue('This is not a list of mods. It starts with vi-mods/1.')
    await pick('Add a mod', 'From a shared list…')
    const panel = screen.getByRole('region', { name: 'Add a list of mods' })
    await userEvent.click(within(panel).getByRole('textbox'))
    await userEvent.paste('hello')
    expect(await within(panel).findByText(/This is not a list of mods/)).toBeInTheDocument()
    await userEvent.click(within(panel).getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('region', { name: 'Add a list of mods' })).not.toBeInTheDocument()
  })

  it('takes the mods to another runtime', async () => {
    const third = { ...other, installationId: 'bogdy.00000000000000d0', name: 'VIctory Bogdy' }
    const cannot = { ...other, installationId: 'none.00000000000000e0', name: 'No loader', supported: false }
    renderPage(makeView({ installations: [makeView({}, true).installations[0], other, third, cannot] }, true))
    vi.spyOn(modsApi, 'share').mockResolvedValue(LINE)
    const read = vi.spyOn(modsApi, 'set').mockResolvedValue(set({ offer: null, mods: [{ id: 'cats', name: 'Cats', version: '2', fate: 'on', has: '2' }] }))
    await userEvent.click(await screen.findByRole('button', { name: 'Use them on another runtime' }))
    const panel = await screen.findByRole('region', { name: 'Use these mods on another runtime' })
    expect(within(panel).queryByRole('textbox')).not.toBeInTheDocument()
    expect(await within(panel).findByText('There is nothing to install for LarpCity.')).toBeInTheDocument()
    expect(read).toHaveBeenLastCalledWith(other.installationId, LINE)
    const runtimes = within(panel).getByLabelText('Runtime for these mods')
    expect(await optionsOf(runtimes)).toEqual(['LarpCity 1.3', 'VIctory Bogdy 1.3'])
    await choose(runtimes, 'VIctory Bogdy 1.3')
    expect(await within(panel).findByText('There is nothing to install for VIctory Bogdy.')).toBeInTheDocument()
    expect(read).toHaveBeenLastCalledWith(third.installationId, LINE)
    // Each may have another list.
    expect(vi.mocked(modsApi.refreshCatalogue).mock.calls).toEqual(expect.arrayContaining([[other.installationId], [third.installationId]]))
  })
})
