import type { DirectoryCheck } from './api'
import { t } from '@/lib/language'

export type FolderKind = 'runtime' | 'game'
export type FolderNote = { message: string; canCreate: boolean }

/** Turns a backend folder check into one sentence for the user. */
export function describeFolder(result: DirectoryCheck, ready: string): FolderNote {
  if (!result.valid) return { message: result.reason ?? t('That folder cannot be used.'), canCreate: Boolean(result.canCreate) }
  if (result.detail?.note) return { message: result.detail.note, canCreate: false }
  if (!result.writable) return { message: t('This folder is read-only for your user. Runtimes can be used from it, but nothing can be saved there.'), canCreate: false }
  return { message: ready, canCreate: false }
}
