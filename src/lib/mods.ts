// Typed IPC for the Mods page (v0.8, M06). Shapes mirror the Rust
// `mods::service` views; see docs/MOD-MANAGEMENT-DESIGN.md. Nothing here can
// launch a session: modded play needs a reviewed runtime contract or a
// trusted runtime that declares its own mod loading ('runtime-declared').
import { invoke } from '@tauri-apps/api/core'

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
/** `asset` is only there for a mod from the signed list. */
export type Source = { kind: SourceKind; name: string; asset?: string }

export type InstallationView = {
  installationId: string; runtimeId: string; name: string; version: string; root: string
  active: boolean; availability: Availability; supported: boolean; profiles: number
}
export type DetachedView = { installationId: string; runtimeId: string; profiles: string[]; enabledMods: number; consents: number; root: string | null }
export type UsedBy = { installationId: string; profile: string; detached: boolean }
export type VersionView = {
  digest: string; name: string; version: string | null; source: Source; importedAt: number; totalBytes: number
  files: number; plugins: string[]; dataFiles: number; manifest: Manifest | null; usedBy: UsedBy[]; deployed: boolean
}
export type LibraryModView = { id: string; name: string; versions: VersionView[] }
export type ProfileModView = {
  id: string; digest: string; enabled: boolean; name: string; version: string | null
  consent: ConsentState | null; declaration: Declaration | null; plugins: string[]; missing: boolean; newer: string | null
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
/** `issues` are the blocking issues enabling it would add; it then stays disabled. */
export type Installed = { name: string; profile: string | null; enabled: boolean; issues: IssueView[] }
export type IntegrityProblem = { digest: string; id: string; problem: string }

export type Edit =
  | { action: 'createProfile'; profile: string; name: string }
  | { action: 'renameProfile'; profile: string; name: string }
  | { action: 'deleteProfile'; profile: string }
  | { action: 'select'; profile: string | null }
  | { action: 'addMod'; profile: string; digest: string }
  | { action: 'updateMod'; profile: string; digest: string }
  | { action: 'setEnabled'; profile: string; modId: string; enabled: boolean }
  | { action: 'removeMod'; profile: string; modId: string }
  | { action: 'resolve'; profile: string; path: string; winner: string | null }
  | { action: 'transferProfile'; profile: string; to: string }

/** A mod in the signed list. `version` is the newest one the launcher can install. */
export type CatalogueCard = {
  id: string; name: string; author: string; summary: string; kind: 'mod' | 'framework'; categories: string[]
  downloads: number; version: string; released: string; size: number
  /** How many pictures `picture` can show. */
  pictures: number
}
export type CatalogueView = {
  /** When the publisher made the list; null before the first one was fetched. */
  generated: string | null
  mods: CatalogueCard[]
  /** Why this runtime gets no list at all. */
  unavailable: string | null
}
export type CataloguePage = CatalogueCard & {
  description: string; howToUse: string; homepage: string; license: string; hotkeys: string[]
  requires: { id: string; name: string; min: string | null }[]
  conflicts: string[]
  versions: { version: string; released: string; size: number; changelog: string }[]
}
/** One mod an install downloads, or only turns on (`download` is 0 and `digest` set). */
export type OfferStep = {
  id: string; name: string; author: string; homepage: string; license: string; version: string | null
  download: number; replaces: { version: string | null; listed: boolean } | null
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
}

export const modsApi = {
  /** The stored list, at once. `refreshCatalogue` fetches a newer one. */
  catalogue: (installation?: string | null) => invoke<CatalogueView>('mods_catalogue', { installation: installation ?? null }),
  /** Asks at most once an hour; true when there is a newer list. */
  refreshCatalogue: () => invoke<boolean>('mods_refresh_catalogue'),
  catalogueEntry: (id: string) => invoke<CataloguePage>('mods_catalogue_entry', { id }),
  /** What installing a mod does, or the reason why it cannot be installed. */
  offer: (installation: string, id: string) => invoke<Offer>('mods_offer', { installation, id }),
  /**
   * Installs exactly what the offer said. Watched and cancelled like a runtime's
   * install (`api.installProgress`, `api.cancelRuntimeInstall`).
   */
  acceptOffer: ({ installation, id, identity }: Offer) => invoke<Installed>('mods_accept_offer', { installation, id, identity }),
  /** A picture as a `data:` address, fetched by the back end the first time. */
  picture: (id: string, index: number, size: 'small' | 'large') => invoke<string>('mods_picture', { id, index, size }),
  state: (installation?: string | null) => invoke<ModsView>('mods_state', { installation: installation ?? null }),
  preview: (path: string, kind: SourceKind) => invoke<PreviewView>('mods_preview', { path, kind }),
  /** Imports a previewed package and enables it in the installation's active
   * profile. Its code is allowed only when `allowCode` was ticked in the preview. */
  install: (request: InstallRequest) => invoke<Installed>('mods_import', { request }),
  removeVersion: (digest: string) => invoke<void>('mods_remove_version', { digest }),
  verifyLibrary: () => invoke<IntegrityProblem[]>('mods_verify_library'),
  edit: (installation: string, edit: Edit) => invoke<void>('mods_edit', { installation, edit }),
  consentRequest: (installation: string, digest: string) => invoke<ConsentRequest>('mods_consent_request', { installation, digest }),
  grantConsent: (installation: string, digest: string, identity: string) =>
    invoke<void>('mods_grant_consent', { installation, digest, identity }),
  revokeConsent: (installation: string, modId: string) => invoke<number>('mods_revoke_consent', { installation, modId }),
  adopt: (from: string, to: string) => invoke<number>('mods_adopt_profiles', { from, to }),
  forgetDetached: (installation: string) => invoke<void>('mods_forget_detached', { installation }),
}
