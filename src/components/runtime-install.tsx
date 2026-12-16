import { Download, ExternalLink, RefreshCw, ShieldAlert, Trash2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, type CatalogRuntime, type InstallOutcome, type InstallProgress } from '@/lib/api'
import { Button } from './ui/button'
import { BusyButton, formatBytes, Notice, WebLink } from './shared'

/**
 * One-click installs of community runtimes. Each install takes the project's
 * newest release; the user confirms that they trust the project first.
 * Delete removes an install and everything in its folder.
 */
export function InstallRuntimes({ disabled, onInstalled, onDeleted }: {
  disabled: boolean
  onInstalled: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
  onDeleted?: () => Promise<void> | void
}) {
  const [catalog, setCatalog] = useState<CatalogRuntime[] | null>(null)
  const [confirming, setConfirming] = useState<CatalogRuntime | null>(null)
  const [deleting, setDeleting] = useState<CatalogRuntime | null>(null)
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
          : `${runtime.name} ${outcome.tag} is installed${runtime.installed ? '' : ' and selected'}. Press Play to start it.`,
      })
    } catch (error) {
      setMessage({ text: String(error), error: true })
    } finally {
      setInstalling(null)
      setProgress(null)
      void load()
    }
  }

  const remove = async (runtime: CatalogRuntime) => {
    setDeleting(null)
    setMessage(null)
    setInstalling(runtime.id)
    try {
      await api.deleteRuntime(runtime.id, runtime.name)
      await onDeleted?.()
      setMessage({ error: false, text: `${runtime.name} was deleted.` })
    } catch (error) {
      setMessage({ text: String(error), error: true })
    } finally {
      setInstalling(null)
      void load()
    }
  }

  const busy = Boolean(installing) || disabled
  return <section className="panel padded" aria-label="Install a runtime">
    <div className="section-title"><h2><Download size={18} /> Install a runtime</h2></div>
    <p className="panel-note flow">
      One click downloads the newest release of a community runtime, checks it against the SHA-256 that GitHub
      records for the file (or, on the project's own forge, that the project publishes with it), and sets it up. VI Launcher does
      not review these projects.
    </p>
    {message && <Notice error={message.error}>{message.text}</Notice>}
    {!catalog && !message && <p className="panel-note">Reading the runtime list…</p>}
    <div className="setting-list runtime-catalog">
      {catalog?.map(runtime => <div className="setting-row" key={runtime.id}>
        <div>
          <strong>{runtime.name}{runtime.installed && <span className="status-chip good tag">{runtime.installed.tag}</span>}</strong>
          <p>{runtime.summary}{runtime.note ? ` ${runtime.note}` : ''}</p>
          <WebLink className="catalog-link" href={runtime.url} onError={text => setMessage({ text, error: true })}>
            {runtime.url.replace('https://', '')} <ExternalLink size={12} aria-hidden />
          </WebLink>
          {installing === runtime.id && <InstallState progress={progress} />}
        </div>
        <span className="actions">
          <BusyButton size="sm" variant={runtime.installed ? 'outline' : 'default'} busy={installing === runtime.id}
            disabled={busy || confirming !== null || deleting !== null} aria-label={`${runtime.installed ? 'Update' : 'Install'} ${runtime.name}`}
            onClick={() => runtime.installed ? void install(runtime) : setConfirming(runtime)}>
            {runtime.installed ? <><RefreshCw /> Update</> : <><Download /> Install</>}
          </BusyButton>
          {(runtime.installed || runtime.present) && <Button size="sm" variant="ghost" aria-label={`Delete ${runtime.name}`}
            disabled={busy || confirming !== null || deleting !== null} onClick={() => setDeleting(runtime)}>
            <Trash2 /> Delete
          </Button>}
        </span>
      </div>)}
    </div>
    {confirming && <TrustWarning name={confirming.name} url={confirming.url} confirm="I trust it, install"
      onConfirm={() => void install(confirming)} onCancel={() => setConfirming(null)} />}
    {deleting && <div className="install-warning" role="alertdialog" aria-label={`Delete ${deleting.name}?`}>
      <Trash2 size={20} aria-hidden />
      <div>
        <strong>Delete {deleting.name} and everything in its folder?</strong>
        <p>
          This removes the runtime with its saves, settings, Proton prefix and caches. It cannot be undone.
          Backups of its saves stay on the Saves page until you delete them there.
        </p>
        <div className="actions">
          <Button size="sm" variant="danger" onClick={() => void remove(deleting)}>Delete {deleting.name}</Button>
          <Button size="sm" variant="ghost" onClick={() => setDeleting(null)}>Cancel</Button>
        </div>
      </div>
    </div>}
  </section>
}

/**
 * The one confirmation before a runtime first runs: nobody reviewed it, it
 * runs with the user's permissions, and the user must make sure it is safe.
 */
export function TrustWarning({ name, url, confirm, onConfirm, onCancel }: {
  name: string; url?: string; confirm: string; onConfirm: () => void; onCancel: () => void
}) {
  return <div className="install-warning" role="alertdialog" aria-label={`Trust ${name}?`}>
    <ShieldAlert size={20} aria-hidden />
    <div>
      <strong>Make sure {name} is safe before you use it</strong>
      <p>
        Nobody reviewed this runtime for you. It runs with your user's permissions and can read and change your files.
        {url ? <> Look at <WebLink href={url}>{url.replace('https://', '')}</WebLink> and continue</> : ' Continue'} only
        if you trust where it comes from. Play will not ask again.
      </p>
      <div className="actions">
        <Button size="sm" onClick={onConfirm}>{confirm}</Button>
        <Button size="sm" variant="ghost" onClick={onCancel}>Cancel</Button>
      </div>
    </div>
  </div>
}

function InstallState({ progress }: { progress: InstallProgress | null }) {
  const downloading = progress?.phase === 'Downloading' && progress.total > 0
  return <div className="install-progress">
    <span>{progress?.phase ?? 'Starting'}{downloading ? ` · ${formatBytes(progress.received)} of ${formatBytes(progress.total)}` : '…'}</span>
    <progress className="task-progress" aria-label="Install progress"
      max={downloading ? progress.total : undefined} value={downloading ? progress.received : undefined} />
  </div>
}
