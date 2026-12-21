import { describe, expect, it } from 'vitest'
import { catalogue } from './catalogue'
import { runtime as fixtureRuntime } from '@/test/fixtures'
import type { Runtime } from './api'

const base = (): Runtime => structuredClone(fixtureRuntime)
const ids = (runtime: Runtime) => catalogue(runtime).map(tag => tag.id)

describe('compatibility catalogue', () => {
  it('distinguishes supported and reviewed builds', () => {
    const runtime = base()
    runtime.launchIssue = null
    runtime.contract.source = 'reviewed'
    expect(ids(runtime)).toEqual(['supported', 'reviewed', 'no-mods'])
  })

  it('labels imported, user-supplied and unsupported builds without implying trust', () => {
    const runtime = base()
    runtime.launchIssue = 'The executable does not match the reviewed hash'
    runtime.contract.source = 'imported'
    expect(ids(runtime)).toEqual(['unsupported', 'imported', 'no-mods'])
    expect(catalogue(runtime)[0]).toMatchObject({ tone: 'bad', detail: runtime.launchIssue })
    runtime.contract.source = 'userSupplied'
    expect(catalogue(runtime)[1]).toMatchObject({ label: 'User-supplied', tone: 'neutral' })
  })

  it('labels a native Linux runtime', () => {
    const runtime = base()
    runtime.launchIssue = null
    runtime.contract.source = 'userSupplied'
    runtime.platform = 'native-linux'
    expect(ids(runtime)).toEqual(['supported', 'userSupplied', 'native', 'no-mods'])
    runtime.platform = 'windows'
    expect(ids(runtime)).not.toContain('native')
  })

  it('reports mod availability only from the backend contract', () => {
    const runtime = base()
    runtime.contract.capabilities.mods = { state: 'unavailable', why: 'notVerified', reason: 'Mod support has not been verified.' }
    expect(catalogue(runtime).at(-1)).toMatchObject({ id: 'mods-unavailable', detail: 'Mod support has not been verified.' })
    runtime.contract.capabilities.mods = { state: 'available', contract: {} }
    expect(catalogue(runtime).at(-1)).toMatchObject({ id: 'mods', label: 'Mods reviewed' })
    runtime.contract.capabilities.mods = { state: 'available', contract: { mechanism: 'runtime-declared' } }
    expect(catalogue(runtime).at(-1)).toMatchObject({ id: 'mods', label: 'Mods declared' })
  })
})
