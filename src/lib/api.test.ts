import { beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { api } from './api'
import { modsApi } from './mods'

beforeEach(() => {
  invoke.mockReset()
  invoke.mockResolvedValue(undefined)
})

describe('Tauri IPC contract', () => {
  it('resolves setup and status through their command names', async () => {
    invoke.mockResolvedValueOnce({ version: 1 }).mockResolvedValueOnce([])
    await expect(api.setup()).resolves.toEqual({ version: 1 })
    await api.status(true)
    expect(invoke).toHaveBeenNthCalledWith(1, 'setup_data')
    expect(invoke).toHaveBeenNthCalledWith(2, 'session_status', { includeLogs: true })
  })

  it('passes import, selection and launch arguments unchanged', async () => {
    await api.importRuntime('/srv/Games/runtime', undefined)
    await api.select('cnf-v117-amd')
    await api.launch('DiagnosticPlay')
    expect(invoke).toHaveBeenNthCalledWith(1, 'import_runtime', { folder: '/srv/Games/runtime', descriptor: undefined })
    expect(invoke).toHaveBeenNthCalledWith(2, 'select_runtime', { id: 'cnf-v117-amd' })
    expect(invoke).toHaveBeenNthCalledWith(3, 'launch', { kind: 'DiagnosticPlay' })
    await api.launch('Play', 'modded')
    expect(invoke).toHaveBeenLastCalledWith('launch', { kind: 'Play', session: 'modded' })
  })

  it('names mods and pictures, never an address, when browsing', async () => {
    await modsApi.catalogue()
    await modsApi.refreshCatalogue('larpcity.1')
    await modsApi.catalogueEntry('larpcity.1', 'companion-pets')
    await modsApi.picture('native', 'companion-pets', 0, 'small')
    expect(invoke).toHaveBeenNthCalledWith(1, 'mods_catalogue', { installation: null })
    expect(invoke).toHaveBeenNthCalledWith(2, 'mods_refresh_catalogue', { installation: 'larpcity.1' })
    expect(invoke).toHaveBeenNthCalledWith(3, 'mods_catalogue_entry', { installation: 'larpcity.1', id: 'companion-pets' })
    expect(invoke).toHaveBeenNthCalledWith(4, 'mods_picture', { list: 'native', id: 'companion-pets', index: 0, size: 'small' })
  })

  it('installs a mod, and what it needs, only as the offer said', async () => {
    const offer = {
      installation: 'larpcity.037de6c51b5e8012', id: 'kerosene', name: 'Kerosene', identity: 'ab'.repeat(32),
      steps: [], download: 0, turnsOff: [], sharedHotkeys: [],
      missing: { downloads: [], packages: ['git'], command: 'pacman -S git', help: null, optional: false },
    }
    await modsApi.offer(offer.installation, offer.id)
    await modsApi.acceptOffer(offer)
    expect(invoke).toHaveBeenNthCalledWith(1, 'mods_offer', { installation: offer.installation, id: 'kerosene' })
    expect(invoke).toHaveBeenNthCalledWith(2, 'mods_accept_offer', {
      installation: offer.installation, id: 'kerosene', identity: offer.identity, command: 'pacman -S git',
    })
  })

  it('names the project the user saw when installing or building', async () => {
    await api.installRuntime('larpcity', 'https://git.larpcity.xyz/larpcity/larp', false)
    await api.buildRuntime('larpcity', 'https://git.larpcity.xyz/larpcity/larp', true)
    await api.refreshRuntimeCatalog()
    expect(invoke).toHaveBeenNthCalledWith(1, 'install_runtime', { id: 'larpcity', project: 'https://git.larpcity.xyz/larpcity/larp', trusted: false })
    expect(invoke).toHaveBeenNthCalledWith(2, 'build_runtime', { id: 'larpcity', project: 'https://git.larpcity.xyz/larpcity/larp', trusted: true })
    expect(invoke).toHaveBeenNthCalledWith(3, 'refresh_runtime_catalog')
    await api.foundRuntimes()
    await api.useFoundRuntime('pengvin')
    expect(invoke).toHaveBeenNthCalledWith(4, 'found_runtimes')
    expect(invoke).toHaveBeenNthCalledWith(5, 'use_found_runtime', { id: 'pengvin' })
  })

  it('passes graphics settings and destructive confirmations', async () => {
    const settings = { preset: 'Custom' as const, mode: '1080p', options: { display: 'windowed' } }
    await api.settings('cnf-v117-amd', settings)
    await api.restore('cnf', '100-fixture')
    await api.deleteBackup('100-fixture')
    expect(invoke).toHaveBeenNthCalledWith(1, 'save_settings', { id: 'cnf-v117-amd', settings })
    expect(invoke).toHaveBeenNthCalledWith(2, 'restore_backup', { profile: 'cnf', id: '100-fixture', confirmation: '100-fixture' })
    expect(invoke).toHaveBeenNthCalledWith(3, 'delete_backup', { id: '100-fixture', confirmation: '100-fixture' })
  })

  it('maps update notification calls to their commands without extra data', async () => {
    await api.launcherUpdate()
    await api.checkUpdates(true)
    await api.launcherUpdateSettings(true, true, false, 'stable')
    await api.dismissLauncherUpdate('0.6.0', true)
    await api.openReleaseLink('https://github.com/Benflex1/VI-Launcher/releases/tag/v0.6.0')
    expect(invoke.mock.calls).toEqual([
      ['launcher_update_view'],
      ['check_updates', { automatic: true }],
      ['launcher_update_settings', { autoCheck: true, everything: true, autoInstall: false, channel: 'stable' }],
      ['launcher_update_dismiss', { version: '0.6.0', remindLater: true }],
      ['open_release_link', { url: 'https://github.com/Benflex1/VI-Launcher/releases/tag/v0.6.0' }],
    ])
  })

  it('propagates backend errors instead of hiding them', async () => {
    invoke.mockRejectedValueOnce('Launcher data could not be migrated')
    await expect(api.setup()).rejects.toBe('Launcher data could not be migrated')
    invoke.mockRejectedValueOnce(new Error('lock busy'))
    await expect(api.launch('Play')).rejects.toThrow('lock busy')
  })
})
