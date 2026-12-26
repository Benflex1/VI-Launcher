import { useEffect, useState } from 'react'
import { api, type InstallProgress, type Missing } from '@/lib/api'
import { repeat } from '@/lib/repeat'
import { Button } from './ui/button'
import { formatBytes } from './shared'
import { listing, plural, rich, said, t } from '@/lib/language'

/** The launcher cannot get all of it: the user has to install packages first. */
export const byHand = (missing?: Missing | null) => Boolean(missing?.packages.length && !missing.command)

/** What a runtime needs, and the exact command that runs as administrator.
 * `along`: it comes with an install the text around it is about. */
export function NeedsNote({ missing, along = false }: { missing?: Missing | null; along?: boolean }) {
  if (!missing) return null
  const size = missing.downloads.reduce((sum, download) => sum + download.size, 0)
  const names = listing(missing.downloads.map(download => download.name))
  const what = size > 1024 * 1024 ? `${names} (${formatBytes(size)})` : names
  const packages = listing(missing.packages)
  const system = missing.optional
    ? along ? t('Your system also installs {packages}, which keeps the game off the network.', { packages }) : t('Your system installs {packages}, which keeps the game off the network.', { packages })
    : along ? t('Your system also installs {packages}.', { packages }) : t('Your system installs {packages}.', { packages })
  return <>
    {missing.downloads.length > 0 && <p>{along
      ? plural(missing.downloads.length, 'Pierhead also downloads {what} into its own folder and deletes it with the last runtime that needs it.',
        'Pierhead also downloads {what} into its own folder and deletes them with the last runtime that needs them.', { what })
      : plural(missing.downloads.length, 'Pierhead downloads {what} into its own folder and deletes it with the last runtime that needs it.',
        'Pierhead downloads {what} into its own folder and deletes them with the last runtime that needs them.', { what })}</p>}
    {missing.packages.length > 0 && missing.command && <p>{system} {rich('It asks for your password and runs: {command}', { command: <code>{missing.command}</code> })}</p>}
    {missing.why && <p>{said(missing.why)}</p>}
    {byHand(missing) && <p>{along ? t('It also needs {packages}.', { packages }) : t('It needs {packages}.', { packages })} {said(missing.help ?? '')}</p>}
  </>
}

/** Progress of the one install that can run, asked for while `running`. */
export function useInstallProgress(running: boolean) {
  const [progress, setProgress] = useState<InstallProgress | null>(null)
  useEffect(() => {
    if (!running) return
    let canceled = false
    const end = repeat(async () => {
      const next = await api.installProgress().catch(() => undefined)
      if (next !== undefined && !canceled) setProgress(next)
      return 400
    })
    return () => {
      canceled = true
      end()
      setProgress(null)
    }
  }, [running])
  return progress
}

export function InstallState({ progress, onCancel }: { progress: Omit<InstallProgress, 'id'> | null; onCancel?: () => void }) {
  const measured = progress !== null && progress.total > 0
  const amount = !measured ? '…'
    // Some downloads are only known in percent.
    : progress.phase.startsWith('Downloading') && progress.total > 100 ? `, ${t('{done} of {total}', { done: formatBytes(progress.received), total: formatBytes(progress.total) })}`
      : progress.phase === 'Building' ? `, ${t('part {part} of {total}', { part: progress.received, total: progress.total })}`
        : `, ${Math.floor(100 * progress.received / progress.total)}%`
  return <div className="progress">
    <div>{progress ? said(progress.phase) : t('Starting')}{amount}
      {onCancel && <Button size="sm" variant="quiet" aria-label={t('Cancel the install')} onClick={onCancel}>{t('Cancel')}</Button>}</div>
    <progress aria-label={t('Install progress')}
      max={measured ? progress.total : undefined} value={measured ? progress.received : undefined} />
  </div>
}
