import { useEffect, useState } from 'react'
import { api, type InstallProgress, type Missing } from '@/lib/api'
import { repeat } from '@/lib/repeat'
import { Button } from './ui/button'
import { formatBytes } from './shared'

const listed = (names: string[]) => names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`

/** The launcher cannot get all of it: the user has to install packages first. */
export const byHand = (missing?: Missing | null) => Boolean(missing?.packages.length && !missing.command)

/** What a runtime needs, and the exact command that runs as administrator.
 * `along`: it comes with an install the text around it is about. */
export function NeedsNote({ missing, along = false }: { missing?: Missing | null; along?: boolean }) {
  if (!missing) return null
  const size = missing.downloads.reduce((sum, download) => sum + download.size, 0)
  const what = listed(missing.packages)
  const also = along ? 'also ' : ''
  const single = missing.downloads.length === 1
  return <>
    {missing.downloads.length > 0 && <p>
      Pierhead {also}downloads {listed(missing.downloads.map(download => download.name))}{size > 1024 * 1024 && ` (${formatBytes(size)})`} into
      its own folder and deletes {single ? 'it' : 'them'} with the last runtime that needs {single ? 'it' : 'them'}.
    </p>}
    {missing.packages.length > 0 && missing.command && <p>
      {missing.optional
        ? `Your system ${also}installs ${what}, which keeps the game off the network.`
        : `Your system ${also}installs ${what}.`} It asks for your password and runs: <code>{missing.command}</code>
    </p>}
    {missing.why && <p>{missing.why}</p>}
    {byHand(missing) && <p>It {also}needs {what}. {missing.help}</p>}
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
    : progress.phase.startsWith('Downloading') && progress.total > 100 ? `, ${formatBytes(progress.received)} of ${formatBytes(progress.total)}`
      : progress.phase === 'Building' ? `, part ${progress.received} of ${progress.total}`
        : `, ${Math.floor(100 * progress.received / progress.total)}%`
  return <div className="progress">
    <div>{progress?.phase ?? 'Starting'}{amount}
      {onCancel && <Button size="sm" variant="quiet" aria-label="Cancel the install" onClick={onCancel}>Cancel</Button>}</div>
    <progress aria-label="Install progress"
      max={measured ? progress.total : undefined} value={measured ? progress.received : undefined} />
  </div>
}
