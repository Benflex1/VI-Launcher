import type { Runtime, Setup } from './api'
import { t } from '@/lib/language'

export type Tone = 'good' | 'neutral' | 'warn' | 'bad'
export type CatalogueTag = { id: string; label: string; tone: Tone; detail: string }

const SOURCE: Record<Runtime['contract']['source'], Omit<CatalogueTag, 'id'>> = {
  reviewed: { label: t('Reviewed'), tone: 'good', detail: t('Bundled compatibility metadata, independently reviewed and pinned.') },
  imported: { label: t('Imported'), tone: 'neutral', detail: t('A descriptor carried over from an earlier setup of this launcher. Not reviewed.') },
  userSupplied: { label: t('User-supplied'), tone: 'neutral', detail: t('A descriptor you supplied for an installation you own. Not reviewed.') },
}

/**
 * The compatibility catalogue for one runtime, derived only from the
 * backend contract: whether it can launch here, where its metadata came
 * from and whether mods are available. Nothing a
 * descriptor declares about itself is shown as trust.
 */
export function catalogue(runtime: Runtime): CatalogueTag[] {
  const { contract } = runtime
  const tags: CatalogueTag[] = []
  tags.push(runtime.launchIssue
    ? { id: 'unsupported', label: t('Unsupported here'), tone: 'bad', detail: runtime.launchIssue }
    : { id: 'supported', label: t('Supported'), tone: 'good', detail: t('Required files are present and integrity checks pass on this installation.') })
  tags.push({ id: contract.source, ...SOURCE[contract.source] })
  if (runtime.platform === 'native-linux') {
    tags.push({ id: 'native', label: t('Native Linux'), tone: 'neutral', detail: t('Runs as a Linux program, without Wine or Proton.') })
  }
  const mods = contract.capabilities.mods
  if (mods.state === 'available' && (mods.contract as { mechanism?: string } | null)?.mechanism === 'runtime-declared') {
    tags.push({ id: 'mods', label: t('Mods declared'), tone: 'neutral', detail: t('The runtime loads mods itself; the launcher prepares them and asks before code runs.') })
  } else if (mods.state === 'available') {
    tags.push({ id: 'mods', label: t('Mods reviewed'), tone: 'good', detail: t('A reviewed mod contract applies to this exact build.') })
  } else if (mods.state === 'unavailable') {
    tags.push({ id: 'mods-unavailable', label: t('Mods unavailable'), tone: 'warn', detail: mods.reason })
  } else {
    tags.push({ id: 'no-mods', label: t('No mod support'), tone: 'neutral', detail: t('No reviewed mod contract covers this build.') })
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
    ? t('The selected installation at {folder} was not found. Play uses {other} instead. If you moved it, relocate it on the Runtimes page under Missing installations.', { folder: missing.root, other: missing.using })
    : null
}
