import { beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { api } from './api'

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

  it('propagates backend errors instead of hiding them', async () => {
    invoke.mockRejectedValueOnce('Launcher data could not be migrated')
    await expect(api.setup()).rejects.toBe('Launcher data could not be migrated')
    invoke.mockRejectedValueOnce(new Error('lock busy'))
    await expect(api.launch('Play')).rejects.toThrow('lock busy')
  })
})
