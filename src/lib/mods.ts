// Typed IPC for the Mods page (v0.8, M06). Shapes mirror the Rust
// `mods::service` views; see docs/MOD-MANAGEMENT-DESIGN.md. Nothing here can
// launch a session: modded play needs a reviewed runtime contract or a
// trusted runtime that declares its own mod loading ('runtime-declared').
import { invoke } from '@tauri-apps/api/core'
import type { Missing } from './api'
import { listing, said, t } from '@/lib/language'

export type Availability =
  | { state: 'available'; contract: {
    adapterId: string; release: string; asiHosts: string[]; requiresConsent: boolean; mechanism?: 'cnf-native-plugins' | 'runtime-declared'
    /** Lower-case plugin extensions the runtime loads, e.g. ['dll', 'asi'] or ['so']. */
    formats?: string[]
    /** 'packages': each mod in its own folder (PengVIn's native .so packages). */
    layout?: 'flat' | 'packages'
    modded?: { state: { winePrefix: 'isolated' | 'not-used' } }
  } }
  | { state: 'unavailable'; reason: string }
  | { state: 'loaderDisabled'; reason: string }
  | { state: 'noLoader'; reason: string }
  | { state: 'unknown'; reason: string }

/**
 * What a mod's code may do on a runtime. Only a reviewed contract comes with a
 * sandbox. A runtime that loads mods itself runs them as the user, with every
 * file in reach; Play only takes the network away.
 */
export const powers = (availability: Availability | undefined) =>
  availability?.state === 'available' && availability.contract.mechanism !== 'runtime-declared'
    ? t("On this runtime the code of a mod runs inside the game's sandbox, which holds the modded saves and caches.")
    : t("On this runtime the code of a mod runs with your user's permissions and can read and change your files.")

/** Whether a runtime loads only mods made for native Linux builds. */
export const isNative = (availability: Availability | undefined) =>
  availability?.state === 'available' && Boolean(availability.contract.formats?.length) && availability.contract.formats!.every(format => format === 'so')

export type Declaration = 'silent' | 'thisRelease' | 'otherReleases' | 'otherRuntimes'
export type ConsentState = 'notRequired' | 'granted' | 'required' | 'changedSinceConsent'
export type FileClass = 'nativePlugin' | 'nestedLibrary' | 'data' | 'manifest' | 'installer' | 'protectedName' | 'shaderReplacement' | 'gameArchive'
export type SourceKind = 'folder' | 'archive'

export type Issue =
  | { kind: 'capabilityUnavailable' }
  | { kind: 'fileCollision'; path: string; mods: string[]; winner: string | null }
  | { kind: 'fileFolderClash'; path: string; mods: string[] }
  | { kind: 'missingDependency'; id: string; requires: string; installedButDisabled: boolean }
  | { kind: 'declaredIncompatibility'; id: string; with: string }
  | { kind: 'structural'; id: string; path: string; detail: string }
  | { kind: 'unknownCompatibility'; id: string; declaration: Declaration }
  | { kind: 'consentRequired'; id: string; digest: string }
  | { kind: 'staleResolution'; path: string; winner: string }
  | { kind: 'folderCaseMismatch'; spellings: string[]; mods: string[] }
  | { kind: 'duplicateMod'; id: string }
  | { kind: 'missingFromLibrary'; id: string; digest: string }
export type IssueView = Issue & { blocking: boolean }

export type PackageProblem =
  | { kind: 'rejectedFile'; path: string; class: FileClass }
  | { kind: 'notX64Plugin'; path: string; detail: string }
  | { kind: 'nestedPlugin'; path: string }
  | { kind: 'hiddenExecutable'; path: string }
  | { kind: 'caseCollision'; paths: string[] }
  | { kind: 'invalidManifest'; problems: string[] }
  | { kind: 'noPlugins' }

export type Manifest = {
  schema: number; id: string; name: string; version: string | null; authors: string[]
  license: string | null; description: string | null; homepage: string | null
  runtimes: { family: 'cnf' | 'victory'; releases: string[] }[]; requires: string[]; conflicts: string[]
}
/** `asset` is only there for a mod from a list. */
export type Source = { kind: SourceKind; name: string; asset?: string }

export type InstallationView = {
  installationId: string; runtimeId: string; name: string; version: string; root: string
  active: boolean; availability: Availability; supported: boolean; profiles: number
}
export type DetachedView = { installationId: string; runtimeId: string; profiles: string[]; enabledMods: number; consents: number; root: string | null }
export type UsedBy = { installationId: string; profile: string; detached: boolean }
export type VersionView = {
  digest: string; name: string; version: string | null; source: Source; importedAt: number; totalBytes: number
  files: number; plugins: string[]; dataFiles: number; manifest: Manifest | null; usedBy: UsedBy[]
}
export type LibraryModView = { id: string; name: string; versions: VersionView[] }
export type ProfileModView = {
  id: string; digest: string; enabled: boolean; name: string; version: string | null
  consent: ConsentState | null; declaration: Declaration | null; plugins: string[]; missing: boolean; newer: string | null
  /**
   * Its settings files in the profile's mods folder; one that ends with `/` is a folder. For a
   * native runtime, the folder its loader gave it for all it keeps.
   */
  settings: string[]
  /** What an update from the list replaced; the user can go back to it once. */
  previous: { version: string | null } | null
  /** The user keeps it on its version, so no update is offered. */
  locked: boolean
}
export type LoadEntry = { file: string; modId: string; loadedBy?: string }
export type PlanView = { issues: IssueView[]; loadOrder: LoadEntry[]; staged: number; deployable: boolean }
export type Generation = { name: string; digest: string; mods: { id: string; digest: string }[]; files: number; created: number; plan?: string }
export type Pointer = { version: number; installation: string; profile: string; current: Generation; previous: Generation | null }
export type ProfileView = {
  id: string; name: string; created: number; updated: number; mods: ProfileModView[]; plan: PlanView
  deployment: Pointer | null; deploymentProblem: string | null
}
export type ProfilesView = { installationId: string; supported: boolean; selected: string | null; profiles: ProfileView[] }
export type ModsView = {
  problem: string | null
  installations: InstallationView[]
  detached: DetachedView[]
  installation: string | null
  library: LibraryModView[]
  profiles: ProfilesView | null
}
export type PreviewView = {
  source: Source; packageRoot: string; proposedId: string | null; idEditable: boolean; digest: string; totalBytes: number
  files: { path: string; size: number; class: FileClass }[]; problems: PackageProblem[]; manifest: Manifest | null
  existing: string | null; otherVersions: string[]; importable: boolean
}
export type ConsentSubject = {
  modId: string; name: string; digest: string
  codeFiles: { path: string; sha256: string; machine: number | null }[]
  declared: { id: string; name: string; version: string | null; authors: string[]; homepage: string | null; requires: string[]; conflicts: string[]; runtimes: [string, string[]][] } | null
}
export type ConsentRequest = { subject: ConsentSubject; identity: string; state: ConsentState }
export type InstallRequest = {
  path: string; kind: SourceKind; digest: string; id: string | null; installation: string | null; allowCode: boolean
}
/** `issues` are the blocking issues enabling it would add; it then stays disabled.
 * With `kept` it was an update that was not made for them: the old version is still on. */
export type Installed = { name: string; profile: string | null; enabled: boolean; issues: IssueView[]; kept: boolean }
export type IntegrityProblem = { digest: string; id: string; problem: string }

export type Edit =
  | { action: 'createProfile'; profile: string; name: string }
  | { action: 'renameProfile'; profile: string; name: string }
  | { action: 'deleteProfile'; profile: string }
  | { action: 'select'; profile: string | null }
  | { action: 'addMod'; profile: string; digest: string }
  | { action: 'updateMod'; profile: string; digest: string }
  | { action: 'goBack'; profile: string; modId: string }
  | { action: 'setLocked'; profile: string; modId: string; locked: boolean }
  | { action: 'setEnabled'; profile: string; modId: string; enabled: boolean }
  | { action: 'removeMod'; profile: string; modId: string }
  | { action: 'resolve'; profile: string; path: string; winner: string | null }

/** A mod in a list. `version` is the newest one the launcher can install. */
export type CatalogueCard = {
  id: string; name: string; author: string; summary: string; kind: 'mod' | 'framework'; categories: string[]
  downloads: number; version: string; released: string; size: number
  /** The list it is from. */
  list: ListName
  /** How many pictures `picture` can show. */
  pictures: number
  /** Its own symbol, an SVG file. */
  icon: string | null
}
/** 'windows': aVIary's, whose curators review and sign it. 'native': PengVIn's
 * community's, for native Linux runtimes. Nobody vouches for what is in that. */
export type ListName = 'windows' | 'native'
export type CatalogueView = {
  list: ListName
  /** When the publisher made the list; null before the first one was fetched. */
  generated: string | null
  mods: CatalogueCard[]
  /** Why this runtime gets no list at all. */
  unavailable: string | null
}
export type CataloguePage = CatalogueCard & {
  description: string; howToUse: string; homepage: string; license: string; hotkeys: string[]
  /** What its keys do, as a text for people. */
  controls: string
  requires: { id: string; name: string; min: string | null }[]
  conflicts: string[]
  versions: VersionNotes[]
  /** The page with exactly the code that is installed, for a native mod. */
  code: string | null
  viseScript: boolean
  /** Whose mod it was made from. */
  upstream: string | null
}
/** A listed version and what its author says about it. */
export type VersionNotes = { version: string; released: string; size: number; changelog: string }
/** One mod an install gets, or only turns on when the library has it (`digest`). */
export type OfferStep = {
  id: string; name: string; author: string; homepage: string; license: string; version: string | null
  download: number
  /** It is made from its source on this computer. */
  built: boolean
  /** `movedFrom` is the page of the project that published it before, if that was another one. */
  replaces: { version: string | null; listed: boolean; movedFrom: string | null } | null
  digest: string | null; asset: string | null
}
/** Everything pressing Install does. `identity` goes back unchanged. */
export type Offer = {
  installation: string; id: string; name: string; identity: string
  /** What the mod needs first, the mod itself last. */
  steps: OfferStep[]
  download: number
  /** Enabled mods it does not work with. */
  turnsOff: { id: string; name: string }[]
  sharedHotkeys: { key: string; with: string }[]
  /** Programs a build needs and that are not there yet. */
  missing: Missing | null
}
/** A mod of a shared list and what becomes of it. `version` is the one in the list. */
export type SetMod = { id: string; name: string; version: string | null } & (
  | { fate: 'on'; has: string | null }
  | { fate: 'install'; gets: string }
  | { fate: 'own' }
  | { fate: 'missing'; reason: string })
/** `offer` is null when there is nothing to install. */
export type SetOffer = { mods: SetMod[]; profile: string; offer: Offer | null }
/** A newer version of a mod that Play loads. */
export type Update = {
  offer: Offer
  /** The mod in the list, with its pictures. */
  card: CatalogueCard | null
  /** It only brings new versions of what the user has allowed. Otherwise they look at it first. */
  plain: boolean
  /** What changed since the installed version, newest first. */
  notes: VersionNotes[]
}

/** The updates for the mods of one runtime. */
export type RuntimeUpdates = { installation: string; name: string; updates: Update[] }

export const modsApi = {
  /** The stored list, at once. `refreshCatalogue` fetches a newer one. */
  catalogue: (installation?: string | null) => invoke<CatalogueView>('mods_catalogue', { installation: installation ?? null }),
  /** Asks at most once an hour; true when there is a newer list. */
  refreshCatalogue: (installation?: string | null) => invoke<boolean>('mods_refresh_catalogue', { installation: installation ?? null }),
  /** Finds out which pictures the mods of a list without any have, mostly from
   * what is stored; true when there are other ones than before. */
  refreshPictures: (installation?: string | null) => invoke<boolean>('mods_refresh_pictures', { installation: installation ?? null }),
  catalogueEntry: (installation: string | null, id: string) => invoke<CataloguePage>('mods_catalogue_entry', { installation, id }),
  /** What installing a mod does, or the reason why it cannot be installed. */
  offer: (installation: string, id: string) => invoke<Offer>('mods_offer', { installation, id }),
  /** From the stored list, without network. */
  updates: (installation: string) => invoke<Update[]>('mods_updates', { installation }),
  /** The same for every runtime that has some. */
  allUpdates: () => invoke<RuntimeUpdates[]>('mods_all_updates'),
  openSettings: (installation: string, profile: string, id: string, path: string) => invoke<void>('mods_open_settings', { installation, profile, id, path }),
  /**
   * Installs exactly what the offer said, and first what it lacked. Watched and cancelled like a runtime's
   * install (`api.installProgress`, `api.cancelRuntimeInstall`).
   */
  acceptOffer: ({ installation, id, identity, missing }: Offer) => invoke<Installed>('mods_accept_offer', { installation, id, identity, command: missing?.command ?? null }),
  /** A picture as a `data:` address, fetched by the back end the first time. */
  picture: (list: ListName, id: string, index: number, size: 'small' | 'large') => invoke<string>('mods_picture', { list, id, index, size }),
  state: (installation?: string | null) => invoke<ModsView>('mods_state', { installation: installation ?? null }),
  preview: (path: string, kind: SourceKind) => invoke<PreviewView>('mods_preview', { path, kind }),
  /** Imports a previewed package and enables it in the installation's active
   * profile. Its code is allowed only when `allowCode` was ticked in the preview. */
  install: (request: InstallRequest) => invoke<Installed>('mods_import', { request }),
  removeVersion: (digest: string) => invoke<void>('mods_remove_version', { digest }),
  /** The mods that are on, as one line of text. */
  share: (installation: string) => invoke<string>('mods_share', { installation }),
  /** What adding such a line does. */
  set: (installation: string, text: string) => invoke<SetOffer>('mods_set', { installation, text }),
  acceptSet: (installation: string, text: string, { identity, missing }: Offer) => invoke<Installed>('mods_accept_set', { installation, text, identity, command: missing?.command ?? null }),
  /** Takes the changes back that Play named after a failed session. */
  takeBack: () => invoke<void>('mods_take_back'),
  verifyLibrary: () => invoke<IntegrityProblem[]>('mods_verify_library'),
  edit: (installation: string, edit: Edit) => invoke<void>('mods_edit', { installation, edit }),
  consentRequest: (installation: string, digest: string) => invoke<ConsentRequest>('mods_consent_request', { installation, digest }),
  grantConsent: (installation: string, digest: string, identity: string) =>
    invoke<void>('mods_grant_consent', { installation, digest, identity }),
  revokeConsent: (installation: string, modId: string) => invoke<number>('mods_revoke_consent', { installation, modId }),
  adopt: (from: string, to: string) => invoke<number>('mods_adopt_profiles', { from, to }),
  forgetDetached: (installation: string) => invoke<void>('mods_forget_detached', { installation }),
}

export const declarationLabel: Record<Declaration, string> = {
  thisRelease: t('Declared for this release'),
  otherReleases: t('Declared for other releases'),
  otherRuntimes: t('Declared for other runtimes'),
  silent: t('No compatibility declared'),
}

const unknown: Record<Declaration, (mod: string) => string> = {
  thisRelease: mod => t('{mod}: compatibility with this release is unknown (declared for this release).', { mod }),
  otherReleases: mod => t('{mod}: compatibility with this release is unknown (declared for other releases).', { mod }),
  otherRuntimes: mod => t('{mod}: compatibility with this release is unknown (declared for other runtimes).', { mod }),
  silent: mod => t('{mod}: compatibility with this release is unknown (no compatibility declared).', { mod }),
}

export function issueText(issue: IssueView, name: (id: string) => string): string {
  switch (issue.kind) {
    case 'capabilityUnavailable': return t('This installation cannot load mods, so the profile cannot be deployed.')
    case 'fileCollision': return issue.winner
      ? t('{path} is supplied by {mods}; {winner} is used.', { path: issue.path, mods: listing(issue.mods.map(name)), winner: name(issue.winner) })
      : t('{path} is supplied by {mods}. Only one can be used; choose which.', { path: issue.path, mods: listing(issue.mods.map(name)) })
    case 'fileFolderClash': return t('{path} is a file in one mod and a folder in another ({mods}).', { path: issue.path, mods: issue.mods.map(name).join(', ') })
    case 'missingDependency': return issue.installedButDisabled
      ? t('{mod} requires {other}, which is in this profile but disabled.', { mod: name(issue.id), other: name(issue.requires) })
      : t('{mod} requires {other}, which is not in this profile.', { mod: name(issue.id), other: issue.requires })
    case 'declaredIncompatibility': return t('{mod} and {other} declare that they are incompatible.', { mod: name(issue.id), other: name(issue.with) })
    case 'structural': return `${name(issue.id)}: ${issue.path}: ${said(issue.detail)}`
    case 'unknownCompatibility': return unknown[issue.declaration](name(issue.id))
    case 'consentRequired': return t('{mod} contains native code you have not allowed to run.', { mod: name(issue.id) })
    case 'staleResolution': return t('A saved choice for {path} no longer applies.', { path: issue.path })
    case 'folderCaseMismatch': return t('{mods} use the folders {spellings}, which differ only in letter case. The runtime treats them as one folder.', { mods: listing(issue.mods.map(name)), spellings: listing(issue.spellings) })
    case 'duplicateMod': return t('{mod} is enabled more than once.', { mod: name(issue.id) })
    case 'missingFromLibrary': return t('{mod} ({digest}) is no longer in the library. Import it again or remove it from this profile.', { mod: name(issue.id), digest: issue.digest.slice(0, 12) })
  }
}

export function problemText(problem: PackageProblem): string {
  switch (problem.kind) {
    case 'rejectedFile': return ({
      installer: t('{path} is an installer or script. Pierhead never runs it.', { path: problem.path }),
      protectedName: t('{path} would replace a module the runtime depends on.', { path: problem.path }),
      shaderReplacement: t('{path} would replace reviewed shaders.', { path: problem.path }),
      gameArchive: t('{path} is a game archive and cannot be loaded as a mod.', { path: problem.path }),
    } as Record<string, string>)[problem.class] ?? t('{path} cannot be imported.', { path: problem.path })
    case 'notX64Plugin': return `${problem.path}: ${said(problem.detail)}.`
    case 'hiddenExecutable': return t('{path} starts like a Windows or Linux program but has a data file name. It would not be listed as code when you allow the mod to run, so the package is refused.', { path: problem.path })
    case 'nestedPlugin': return t('{path} is below the top folder, where the runtime does not load plugins.', { path: problem.path })
    case 'caseCollision': return t('{paths} differ only in letter case.', { paths: listing(problem.paths) })
    case 'invalidManifest': return `vi-mod.json: ${problem.problems.join('; ')}`
    case 'noPlugins': return t('The package contains no .dll, .asi or .so plugin.')
  }
}

/** What the browser can be narrowed down to, in this order. */
const kinds: Record<string, string> = {
  gameplay: t('Gameplay'), vehicles: t('Vehicles'), characters: t('Characters'), camera: t('Camera'), music: t('Music'), menus: t('Menus'), tools: t('Tools'), coop: t('Co-op'), multiplayer: t('Multiplayer'),
  world: t('World'), 'phone apps': t('Phone apps'), trainers: t('Trainers'),
}
export const kindName = (kind: string) => kinds[kind] ?? kind.charAt(0).toUpperCase() + kind.slice(1)

export type Filter = { text: string; kind: string; sort: 'popular' | 'new' | 'name' }

/** The kinds that are there: the known ones first, so their order stays. */
export function kindsOf(mods: CatalogueCard[]) {
  const there = new Set(mods.flatMap(mod => mod.categories))
  return [...Object.keys(kinds).filter(kind => there.has(kind)), ...[...there].filter(kind => !(kind in kinds)).sort()]
}

/** Every word must be somewhere; a mod whose name has them comes first. */
export function narrow(mods: CatalogueCard[], { text, kind, sort }: Filter) {
  // Some upstream titles include the game name, while their native ports omit it.
  const words = text.trim().toLowerCase().replace(/^gta\s*(?:6|vi)\s+(?=\S)/, '').split(/\s+/).filter(Boolean)
  const has = (where: string) => words.every(word => where.toLowerCase().includes(word))
  const byName = (a: CatalogueCard, b: CatalogueCard) => a.name.localeCompare(b.name)
  const order = {
    popular: (a: CatalogueCard, b: CatalogueCard) => b.downloads - a.downloads || byName(a, b),
    new: (a: CatalogueCard, b: CatalogueCard) => b.released.localeCompare(a.released) || byName(a, b),
    name: byName,
  }[sort]
  return mods
    .filter(mod => (!kind || mod.categories.includes(kind)) && has([mod.name, mod.id, mod.author, mod.summary, ...mod.categories.map(kindName)].join(' ')))
    .sort((a, b) => (words.length ? Number(has(b.name)) - Number(has(a.name)) : 0) || order(a, b))
}

/** Whether Play has a listed mod: the listed version, an older one that may be
 * updated or that the user keeps, or the user's own copy. */
export function presence({ profile, library }: { profile?: ProfileView; library: LibraryModView[] }, card: { id: string; version: string }) {
  const mod = profile?.mods.find(mod => mod.id === card.id)
  if (!mod) return 'none' as const
  const own = !library.flatMap(mod => mod.versions).find(version => version.digest === mod.digest)?.source.asset
  return own ? 'own' as const : mod.version !== card.version ? mod.locked ? 'held' as const : 'older' as const : mod.enabled ? 'on' as const : 'off' as const
}
export type Presence = ReturnType<typeof presence>

/** An address the way people write it. */
export const address = (url: string) => url.replace(/^https:\/\/(www\.)?/, '').replace(/\/$/, '')

/** What is new about an update that is not plain. */
export function newAbout({ offer }: Update, profile?: ProfileView) {
  return [
    ...offer.missing ? [t('It is built on this computer, which needs something more first.')] : [],
    ...offer.steps.flatMap(({ id, name, homepage, digest, replaces }) => {
      if (!replaces) return digest ? t('It also turns on {name}.', { name }) : t('It also installs {name}.', { name })
      if (replaces.movedFrom) return t('{name} now comes from {url}, no longer from {before}.', { name, url: address(homepage), before: address(replaces.movedFrom) })
      if (!replaces.listed) return t('It replaces your own copy of {name}.', { name })
      const mod = profile?.mods.find(mod => mod.id === id)
      if (mod?.locked) return t('It updates {name}, which you keep on its version.', { name })
      if (mod && !mod.enabled) return t('It also turns on {name}.', { name })
      return mod?.consent === 'required' || mod?.consent === 'changedSinceConsent' ? t('{name} may not run its code now, and would again.', { name }) : []
    }),
    ...offer.turnsOff.map(({ name }) => t('It turns off {name}, which does not work with it.', { name })),
  ]
}

/** What came along with a mod and what nothing else in the profile needs. */
export function leftOver({ profile, library }: { profile?: ProfileView; library: LibraryModView[] }, removed: string) {
  const mods = profile?.mods ?? []
  const versions = new Map(library.flatMap(mod => mod.versions).map(version => [version.digest, version]))
  const needs = (id: string) => versions.get(mods.find(mod => mod.id === id)?.digest ?? '')?.manifest?.requires ?? []
  const gone = new Set([removed])
  for (const id of gone) for (const need of needs(id)) gone.add(need)
  // Sets grow while they are walked, so this follows the whole chain. Then
  // everything stays that something else needs, or that the user added.
  for (let kept = true; kept;) {
    kept = false
    for (const id of [...gone]) {
      const mod = mods.find(mod => mod.id === id)
      const listed = mod && versions.get(mod.digest)?.source.asset
      if (id !== removed && (!listed || mods.some(other => !gone.has(other.id) && needs(other.id).includes(id)))) kept = gone.delete(id)
    }
  }
  return mods.filter(mod => gone.has(mod.id) && mod.id !== removed)
}
