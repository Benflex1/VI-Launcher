import { describe, expect, it } from 'vitest'
import { catalogue } from './catalogue'
import { runtime as fixtureRuntime } from '@/test/fixtures'
import type { Runtime } from './api'

const base = (): Runtime => structuredClone(fixtureRuntime)
const ids = (runtime: Runtime) => catalogue(runtime).map(tag => tag.id)

describe('compatibility catalogue', () => {
  it('distinguishes supported, reviewed and managed-install-unavailable', () => {
    const runtime = base()
    runtime.launchIssue = null
    runtime.contract.source = 'reviewed'
    runtime.contract.capabilities.nativeInstall = true
    runtime.contract.managedInstall = { eligible: false, reason: 'Managed installation is not available yet.' }
    const tags = catalogue(runtime)
    expect(tags.map(tag => tag.id)).toEqual(['supported', 'reviewed', 'managed-install-unavailable', 'no-mods'])
    expect(tags[2]).toMatchObject({ tone: 'warn', detail: 'Managed installation is not available yet.' })
  })

  it('labels imported, user-supplied and unsupported builds without implying trust', () => {
    const runtime = base()
    runtime.launchIssue = 'The executable does not match the reviewed hash'
    runtime.contract.source = 'imported'
    runtime.contract.capabilities.nativeInstall = false
    runtime.contract.managedInstall = { eligible: false, reason: 'Only runtimes with reviewed compatibility metadata can be installed.' }
    expect(ids(runtime)).toEqual(['unsupported', 'imported', 'import-only', 'no-mods'])
    expect(catalogue(runtime)[0]).toMatchObject({ tone: 'bad', detail: runtime.launchIssue })
    runtime.contract.source = 'userSupplied'
    expect(catalogue(runtime)[1]).toMatchObject({ label: 'User-supplied', tone: 'neutral' })
  })

  it('reports mod availability only from the backend contract', () => {
    const runtime = base()
    runtime.contract.capabilities.mods = { state: 'unavailable', why: 'notVerified', reason: 'Mod support has not been verified.' }
    expect(catalogue(runtime).at(-1)).toMatchObject({ id: 'mods-unavailable', detail: 'Mod support has not been verified.' })
    runtime.contract.capabilities.mods = { state: 'available', contract: {}, verification: 'verified' }
    expect(catalogue(runtime).at(-1)?.id).toBe('mods')
    runtime.contract.capabilities.mods = { state: 'available', contract: {}, verification: 'candidate' }
    expect(catalogue(runtime).at(-1)).toMatchObject({ id: 'mods-candidate', tone: 'warn' })
    runtime.contract.managedInstall = { eligible: true, reason: null }
    expect(ids(runtime)).toContain('managed-install')
  })
})
