import { Download, ExternalLink, RefreshCw, ShieldAlert } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, type CatalogRuntime, type InstallOutcome, type InstallProgress } from '@/lib/api'
import { Button } from './ui/button'
import { BusyButton, formatBytes, Notice } from './shared'

/**
 * One-click installs of community runtimes. Each install takes the project's
 * newest GitHub release; the user confirms that they trust the project first.
 */
export function InstallRuntimes({ disabled, onInstalled }: {
  disabled: boolean
  onInstalled: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
}) {
  const [catalog, setCatalog] = useState<CatalogRuntime[] | null>(null)
  const [confirming, setConfirming] = useState<CatalogRuntime | null>(null)
  const [installing, setInstalling] = useState<string | null>(null)
  const [progress, setProgress] = useState<InstallProgress | null>(null)
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null)

  const load = () => api.runtimeCatalog().then(setCatalog).catch(error => setMessage({ text: String(error), error: true }))
  useEffect(() => { void load() }, [])
  useEffect(() => {
    if (!installing) return
    const timer = window.setInterval(() => {
      void api.installProgress().then(setProgress).catch(() => undefined)
    }, 400)
    return () => window.clearInterval(timer)
  }, [installing])

  const install = async (runtime: CatalogRuntime) => {
    setConfirming(null)
    setMessage(null)
    setProgress(null)
    setInstalling(runtime.id)
    try {
      const outcome = await api.installRuntime(runtime.id)
      await onInstalled(outcome, !runtime.installed)
      setMessage({
        error: false,
        text: outcome.unchanged
          ? `${runtime.name} ${outcome.tag} is the newest release and already installed.`
          : `${runtime.name} ${outcome.tag} is installed${runtime.installed ? '' : ' and selected'}. Press Play; the first launch asks you to accept its executable.`,
      })
    } catch (error) {
      setMessage({ text: String(error), error: true })
    } finally {
      setInstalling(null)
      setProgress(null)
      void load()
    }
  }

  const busy = Boolean(installing) || disabled
  return <section className="panel padded" aria-label="Install a runtime">
    <div className="section-title"><h2><Download size={18} /> Install a runtime</h2></div>
    <p className="panel-note flow">
      One click downloads the newest release of a community runtime from GitHub, checks it against the SHA-256
      GitHub records for the file, and sets it up. VI Launcher does not review these projects.
    </p>
    {message && <Notice error={message.error}>{message.text}</Notice>}
    {!catalog && !message && <p className="panel-note">Reading the runtime list…</p>}
    <div className="setting-list runtime-catalog">
      {catalog?.map(runtime => <div className="setting-row" key={runtime.id}>
        <div>
          <strong>{runtime.name}{runtime.installed && <span className="status-chip good tag">{runtime.installed.tag}</span>}</strong>
          <p>{runtime.summary}{runtime.note ? ` ${runtime.note}` : ''}</p>
          <a className="catalog-link" href={runtime.url} target="_blank" rel="noreferrer">
            {runtime.url.replace('https://', '')} <ExternalLink size={12} aria-hidden />
          </a>
          {installing === runtime.id && <InstallState progress={progress} />}
        </div>
        <span className="actions">
          <BusyButton size="sm" variant={runtime.installed ? 'outline' : 'default'} busy={installing === runtime.id}
            disabled={busy || confirming !== null} aria-label={`${runtime.installed ? 'Update' : 'Install'} ${runtime.name}`}
            onClick={() => runtime.installed ? void install(runtime) : setConfirming(runtime)}>
            {runtime.installed ? <><RefreshCw /> Update</> : <><Download /> Install</>}
          </BusyButton>
        </span>
      </div>)}
    </div>
    {confirming && <div className="install-warning" role="alertdialog" aria-label={`Install ${confirming.name}?`}>
      <ShieldAlert size={20} aria-hidden />
      <div>
        <strong>Make sure {confirming.name} is safe before you install it</strong>
        <p>
          {confirming.name} is made by a community project, not by VI Launcher, and nobody reviewed its code for you.
          It runs with your user's permissions and can read and change your files. Look at{' '}
          <a href={confirming.url} target="_blank" rel="noreferrer">{confirming.url.replace('https://', '')}</a>{' '}
          and install it only if you trust the project.
        </p>
        <div className="actions">
          <Button size="sm" onClick={() => void install(confirming)}>I trust it, install</Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirming(null)}>Cancel</Button>
        </div>
      </div>
    </div>}
  </section>
}

function InstallState({ progress }: { progress: InstallProgress | null }) {
  const downloading = progress?.phase === 'Downloading' && progress.total > 0
  return <div className="install-progress">
    <span>{progress?.phase ?? 'Starting'}{downloading ? ` · ${formatBytes(progress.received)} of ${formatBytes(progress.total)}` : '…'}</span>
    <progress className="task-progress" aria-label="Install progress"
      max={downloading ? progress.total : undefined} value={downloading ? progress.received : undefined} />
  </div>
}
