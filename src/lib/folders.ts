import { api, type DirectoryCheck } from './api'

export type FolderKind = 'runtime' | 'game'
export type FolderNote = { message: string; canCreate: boolean }

/** Turns a backend folder check into one sentence for the user. */
export function describeFolder(result: DirectoryCheck, ready: string): FolderNote {
  if (!result.valid) return { message: result.reason ?? 'That folder cannot be used.', canCreate: Boolean(result.canCreate) }
  if (result.detail?.note) return { message: result.detail.note, canCreate: false }
  if (!result.writable) return { message: 'This folder is read-only for your user. Runtimes can be used from it, but nothing can be saved there.', canCreate: false }
  return { message: ready, canCreate: false }
}

/**
 * Checks every folder that is about to be saved. Returns the ones that are
 * missing but can be created; throws a readable error for any that cannot be
 * used at all (permission, a file, an unwritable parent).
 */
export async function missingFolders(entries: { path: string; kind: FolderKind }[]): Promise<string[]> {
  const absent = new Set<string>()
  for (const { path, kind } of entries) {
    const result = await api.validateDirectory(path, kind)
    if (result.valid) continue
    if (!result.canCreate) throw new Error(`${path}: ${result.reason ?? 'That folder cannot be used.'}`)
    absent.add(path)
  }
  return [...absent]
}
