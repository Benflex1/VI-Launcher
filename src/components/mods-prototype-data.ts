// Mocked data for the Mods page prototype (v0.8, M06). Not wired to IPC.
// Shapes mirror the Rust `mods::domain` / `mods::plan` serialization so the
// later IPC contract can adopt them. All names are synthetic.

export type Availability =
  | { state: 'available'; capability: { mechanism: 'cnf-native-plugins'; family: 'cnf'; release: string; asiHosts: string[] } }
  | { state: 'loaderDisabled'; reason: string }
  | { state: 'noLoader'; reason: string }
  | { state: 'unknown'; reason: string }

export type Declaration = 'silent' | 'thisRelease' | 'otherReleases' | 'otherRuntimes'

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

/** Mirrors `mods::consent::ConsentState`. */
export type ConsentState = 'notRequired' | 'granted' | 'required' | 'changedSinceConsent'

/** Mirrors `mods::consent::ConsentSubject`: exactly what a grant is bound to. */
export interface ConsentSubject {
  modId: string
  name: string
  digest: string
  codeFiles: { path: string; sha256: string; machine: number | null }[]
  declared: { id: string; name: string; version: string | null; authors: string[]; homepage: string | null; requires: string[]; conflicts: string[] } | null
}

/** Mirrors `mods::domain::PackageProblem`. */
export type PackageProblem =
  | { kind: 'rejectedFile'; path: string; class: 'installer' | 'protectedName' | 'shaderReplacement' | 'gameArchive' }
  | { kind: 'notX64Plugin'; path: string; detail: string }
  | { kind: 'nestedPlugin'; path: string }
  | { kind: 'caseCollision'; paths: string[] }
  | { kind: 'invalidManifest'; problems: string[] }
  | { kind: 'noPlugins' }

/** Mirrors `mods::library::ImportPreview` (reduced to what the page shows). */
export interface ImportPreview {
  source: { kind: 'folder' | 'archive'; name: string }
  packageRoot: string
  proposedId: string | null
  idEditable: boolean
  digest: string
  files: { path: string; size: number; class: string }[]
  problems: PackageProblem[]
  existing: string | null
  otherVersions: string[]
}

export interface LibraryMod {
  id: string
  name: string
  version: string | null
  digest: string
  bytes: number
  plugins: string[]
  dataFiles: number
  declaration: Declaration
  source: 'folder' | 'archive'
  imported: number
}

export interface ProfileMod { id: string; enabled: boolean; consent: ConsentState }

export interface ModProfile { id: string; name: string; mods: ProfileMod[] }

export interface Generation { id: string; digest: string; created: number; current: boolean }

export interface ModsState {
  installation: { runtimeId: string; runtimeName: string; release: string; root: string }
  availability: Availability
  session: string | null
  profiles: ModProfile[]
  library: LibraryMod[]
  issues: Issue[]
  loadOrder: { file: string; modId: string; loadedBy?: string }[]
  generations: Generation[]
  /** Installations with saved profiles that are not discovered now. Kept, never deleted. */
  detached: { installation: string; profiles: number }[]
}

const library: LibraryMod[] = [
  { id: 'example-core', name: 'Example core', version: '2.0.1', digest: '4b1f0c9e2d7a6b38e5f1a2c3d4e5f60718293a4b5c6d7e8f9a0b1c2d3e4f5a6b', bytes: 412_000, plugins: ['ExampleCore.dll'], dataFiles: 3, declaration: 'thisRelease', source: 'archive', imported: 1_765_480_000 },
  { id: 'example-overlay', name: 'Example overlay', version: '1.2.0', digest: '9a8b7c6d5e4f30211203f4e5d6c7b8a99a8b7c6d5e4f30211203f4e5d6c7b8a9', bytes: 96_500, plugins: ['example-overlay.asi'], dataFiles: 1, declaration: 'otherReleases', source: 'folder', imported: 1_765_490_000 },
  { id: 'example-rival', name: 'example-rival', version: null, digest: 'c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00', bytes: 51_200, plugins: ['example-rival.asi'], dataFiles: 1, declaration: 'silent', source: 'archive', imported: 1_765_495_000 },
]

/** A CNF v1.2.4-amd installation as it would look once a reviewed modded
 * wrapper exists (design S2/S3). Today every runtime is unavailable. */
export const mockAvailable: ModsState = {
  installation: { runtimeId: 'cnf-v124-amd', runtimeName: 'CNF v1.2.4-amd', release: '1.2.4-amd', root: '/srv/games/example-cnf' },
  availability: { state: 'available', capability: { mechanism: 'cnf-native-plugins', family: 'cnf', release: '1.2.4-amd', asiHosts: [] } },
  session: null,
  profiles: [
    { id: 'default', name: 'Default', mods: [
      { id: 'example-core', enabled: true, consent: 'granted' },
      { id: 'example-overlay', enabled: true, consent: 'changedSinceConsent' },
      { id: 'example-rival', enabled: true, consent: 'required' },
    ] },
    { id: 'testing', name: 'Testing', mods: [{ id: 'example-core', enabled: true, consent: 'granted' }] },
  ],
  library,
  issues: [
    { kind: 'fileCollision', path: 'shared-fonts.dat', mods: ['example-overlay', 'example-rival'], winner: null },
    { kind: 'declaredIncompatibility', id: 'example-overlay', with: 'example-rival' },
    { kind: 'missingDependency', id: 'example-overlay', requires: 'example-missing', installedButDisabled: false },
    { kind: 'unknownCompatibility', id: 'example-overlay', declaration: 'otherReleases' },
    { kind: 'unknownCompatibility', id: 'example-rival', declaration: 'silent' },
    { kind: 'consentRequired', id: 'example-overlay', digest: '9a8b7c6d5e4f30211203f4e5d6c7b8a99a8b7c6d5e4f30211203f4e5d6c7b8a9' },
    { kind: 'consentRequired', id: 'example-rival', digest: 'c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00' },
    { kind: 'folderCaseMismatch', spellings: ['Fonts', 'fonts'], mods: ['example-core', 'example-rival'] },
  ],
  loadOrder: [
    { file: 'ExampleCore.dll', modId: 'example-core' },
    { file: 'example-overlay.asi', modId: 'example-overlay' },
    { file: 'example-rival.asi', modId: 'example-rival' },
  ],
  generations: [
    { id: 'g-0003', digest: '1f2e3d4c', created: 1_765_496_000, current: true },
    { id: 'g-0002', digest: '5a6b7c8d', created: 1_765_400_000, current: false },
  ],
  detached: [{ installation: 'cnf-v124-amd.fedcba9876543210', profiles: 2 }],
}

/** Synthetic consent subjects for the dialog, keyed by mod ID. */
export const mockSubjects: Record<string, ConsentSubject> = Object.fromEntries(library.map(mod => [mod.id, {
  modId: mod.id,
  name: mod.name,
  digest: mod.digest,
  codeFiles: mod.plugins.map((path, index) => ({ path, sha256: `${index}`.repeat(64).slice(0, 64), machine: 0x8664 })),
  declared: mod.version ? { id: mod.id, name: mod.name, version: mod.version, authors: ['Example Author'], homepage: 'https://example.org/mod', requires: [], conflicts: [] } : null,
}]))

export const mockPreview: ImportPreview = {
  source: { kind: 'folder', name: 'Example Lighting 0.3' },
  packageRoot: 'example-lighting',
  proposedId: 'example-lighting-0-3',
  idEditable: true,
  digest: 'ab12'.repeat(16),
  files: [
    { path: 'example-lighting.asi', size: 64_000, class: 'nativePlugin' },
    { path: 'Lighting/presets.ini', size: 1_200, class: 'data' },
  ],
  problems: [],
  existing: null,
  otherVersions: [],
}

export const mockRejectedPreview: ImportPreview = {
  ...mockPreview,
  source: { kind: 'folder', name: 'Suspicious pack' },
  proposedId: 'suspicious-pack',
  files: [
    { path: 'setup.exe', size: 900_000, class: 'installer' },
    { path: 'dxgi.dll', size: 120_000, class: 'protectedName' },
    { path: 'Data/a.ini', size: 1, class: 'data' },
    { path: 'data/b.ini', size: 1, class: 'data' },
  ],
  problems: [
    { kind: 'rejectedFile', path: 'setup.exe', class: 'installer' },
    { kind: 'rejectedFile', path: 'dxgi.dll', class: 'protectedName' },
    { kind: 'caseCollision', paths: ['Data/', 'data/'] },
    { kind: 'noPlugins' },
  ],
}

/** The honest state of every reviewed CNF build today. */
export const mockDisabled: ModsState = {
  ...mockAvailable,
  availability: { state: 'loaderDisabled', reason: 'This build can load .dll/.asi mods, but its reviewed launch wrapper disables them (LARP_NO_MODS=1). A reviewed modded launch mode is required.' },
  issues: [{ kind: 'capabilityUnavailable' }],
  generations: [],
  detached: [],
}

export const mockVictory: ModsState = {
  ...mockDisabled,
  installation: { runtimeId: 'victory-hwrt', runtimeName: 'VIctory Hardware RT', release: 'hwrt342-consolidated', root: '/srv/games/example-victory' },
  availability: { state: 'noLoader', reason: 'VIctory builds have no mod loader.' },
  profiles: [],
  issues: [],
  loadOrder: [],
}
