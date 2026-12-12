import { open } from '@tauri-apps/plugin-dialog'

export type PickKind = 'directory' | 'file' | 'manifest' | 'archive'

interface PickOptions {
  kind: PickKind
  /** Current value, used as the dialog's starting directory when it is a folder. */
  current?: string
  title?: string
}

/**
 * Opens a narrowly-scoped native picker. Returns the chosen absolute path, or
 * null when the user cancels (the existing value must be left unchanged).
 * Falls back to manual entry in mock/dev where the dialog plugin is unavailable.
 */
export async function pickPath({ kind, current, title }: PickOptions): Promise<string | null> {
  try {
    const directory = kind === 'directory'
    const filters =
      kind === 'manifest'
        ? [{ name: 'Runtime descriptor', extensions: ['json'] }]
        : kind === 'archive'
          ? [{ name: 'Mod archive', extensions: ['zip', 'gz', 'tgz'] }]
          : kind === 'file'
          ? [{ name: 'All files', extensions: ['*'] }]
          : []
    // Start in the current folder when it looks like one; otherwise let the
    // desktop decide its last location.
    const defaultPath = current && current.startsWith('/') ? current : undefined
    const selected = await open({
      directory,
      multiple: false,
      title,
      defaultPath,
      filters: directory ? undefined : filters,
    })
    if (typeof selected === 'string' && selected) return selected
    return null
  } catch {
    // Dialog unavailable (mock mode, unsupported platform). Manual entry remains.
    return null
  }
}
