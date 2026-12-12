import type { Runtime, Setup } from './api'

export type Tone = 'good' | 'neutral' | 'warn' | 'bad'
export type CatalogueTag = { id: string; label: string; tone: Tone; detail: string }

const SOURCE: Record<Runtime['contract']['source'], Omit<CatalogueTag, 'id'>> = {
  reviewed: { label: 'Reviewed', tone: 'good', detail: 'Bundled compatibility metadata, independently reviewed and pinned.' },
  imported: { label: 'Imported', tone: 'neutral', detail: 'A descriptor carried over from an earlier VI Launcher setup. Not reviewed.' },
  userSupplied: { label: 'User-supplied', tone: 'neutral', detail: 'A descriptor you supplied for an installation you own. Not reviewed.' },
  managed: { label: 'Managed', tone: 'neutral', detail: 'Installed by the launcher into its own data folder.' },
}

/**
 * The compatibility catalogue for one runtime, derived only from the
 * backend contract: whether it can launch here, where its metadata came
 * from, how it can be installed and whether mods are available. Nothing a
 * descriptor declares about itself is shown as trust.
 */
export function catalogue(runtime: Runtime): CatalogueTag[] {
  const { contract } = runtime
  const tags: CatalogueTag[] = []
  tags.push(runtime.launchIssue
    ? { id: 'unsupported', label: 'Unsupported here', tone: 'bad', detail: runtime.launchIssue }
    : { id: 'supported', label: 'Supported', tone: 'good', detail: 'Required files are present and integrity checks pass on this installation.' })
  tags.push({ id: contract.source, ...SOURCE[contract.source] })
  const reason = contract.managedInstall.reason ?? ''
  if (contract.managedInstall.eligible) {
    tags.push({ id: 'managed-install', label: 'Managed install', tone: 'good', detail: 'Can be installed and repaired from verified upstream releases.' })
  } else if (!contract.capabilities.nativeInstall) {
    tags.push({ id: 'import-only', label: 'Import-only', tone: 'neutral', detail: 'Use an existing installation of this runtime. The launcher cannot install it.' })
  } else {
    tags.push({ id: 'managed-install-unavailable', label: 'Managed install unavailable', tone: 'warn', detail: reason || 'Managed installation is not available for this runtime.' })
  }
  const mods = contract.capabilities.mods
  if (mods.state === 'available' && mods.verification === 'candidate') {
    tags.push({ id: 'mods-candidate', label: 'Mods: unverified candidate', tone: 'warn', detail: 'An unverified mod contract is enabled for internal acceptance testing only.' })
  } else if (mods.state === 'available') {
    tags.push({ id: 'mods', label: 'Mods reviewed', tone: 'good', detail: 'A reviewed mod contract applies to this exact build.' })
  } else if (mods.state === 'unavailable') {
    tags.push({ id: 'mods-unavailable', label: 'Mods unavailable', tone: 'warn', detail: mods.reason })
  } else {
    tags.push({ id: 'no-mods', label: 'No mod support', tone: 'neutral', detail: 'No reviewed mod contract covers this build.' })
  }
  return tags
}

/**
 * Explains that the selected installation of a runtime was not found and
 * which one launches use instead, or null when the selection is present.
 */
export function fallbackNotice(setup: Setup, runtimeId: string | undefined): string | null {
  const missing = setup.missingActive.find(item => item.runtimeId === runtimeId)
  return missing
    ? `The selected installation at ${missing.root} was not found. Play uses ${missing.using} instead. If you moved it, relocate it under Runtimes → Missing installations.`
    : null
}
