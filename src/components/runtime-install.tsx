import { Check, Download, ExternalLink, Hammer, RefreshCw, ShieldAlert, Trash2, TriangleAlert } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, type CatalogRuntime, type FoundRuntime, type InstallOutcome, type Missing } from '@/lib/api'
import { Button } from './ui/button'
import { byHand, InstallState, NeedsNote, useInstallProgress } from './needs'
import { BusyButton, formatBytes, Notice, WebLink } from './shared'

/**
 * One-click installs of community runtimes. Each install takes the project's
 * newest release; the user confirms that they trust the project first, and
 * again when the project of an installed runtime moved. Some can also be built
 * from source on this computer, so nothing comes from the release package.
 * Delete removes an install and everything in its folder; it is all that is
 * left for a runtime whose project ended. A project its host does not offer any
 * more can still be tried again, because that may change.
 *
 * What a runtime needs and this computer lacks comes along: the question names
 * it. An update asks only when there is something like that.
 *
 * The known list is shown at once and refreshed in the background. A runtime
 * that another installer put on this computer comes first; it is used where it
 * is, and nothing of it is changed.
 */
export function InstallRuntimes({ disabled, onInstalled, onDeleted }: {
  disabled: boolean
  onInstalled: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
  onDeleted?: () => Promise<void> | void
}) {
  const [catalog, setCatalog] = useState<CatalogRuntime[] | null>(null)
  const [found, setFound] = useState<FoundRuntime[]>([])
  const [using, setUsing] = useState<FoundRuntime | null>(null)
  const [confirming, setConfirming] = useState<{ runtime: CatalogRuntime; build: boolean } | null>(null)
  const [building, setBuilding] = useState<CatalogRuntime | null>(null)
  const [deleting, setDeleting] = useState<CatalogRuntime | null>(null)
  const [installing, setInstalling] = useState<string | null>(null)
  const [cancellable, setCancellable] = useState(false)
  const progress = useInstallProgress(cancellable)
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null)

  const load = () => api.runtimeCatalog().then(setCatalog).catch(error => setMessage({ text: String(error), error: true }))
  const look = () => api.foundRuntimes().then(setFound).catch(() => undefined)
  useEffect(() => {
    void load()
    void look()
    api.refreshRuntimeCatalog().then(changed => { if (changed) void load() }).catch(() => undefined)
  }, [])

  const install = async (runtime: CatalogRuntime, build: boolean, trusted: boolean) => {
    setConfirming(null)
    setBuilding(null)
    setMessage(null)
    setInstalling(runtime.id)
    setCancellable(true)
    try {
      const outcome = await (build ? api.buildRuntime : api.installRuntime)(runtime.id, runtime.url, trusted, runtime.missing?.command)
      await onInstalled(outcome, !runtime.installed)
      setMessage({
        error: false,
        text: outcome.unchanged
          ? `${runtime.name} ${outcome.tag} is the newest release and already installed.`
          : `${runtime.name} ${outcome.tag} is ${build ? 'built and installed' : 'installed'}${runtime.installed ? '' : ' and selected'}. Press Play to start it.`,
      })
    } catch (error) {
      setMessage({ text: String(error), error: true })
    } finally {
      setInstalling(null)
      setCancellable(false)
      void load()
    }
  }

  const use = async (runtime: FoundRuntime) => {
    setUsing(null)
    setMessage(null)
    setInstalling(runtime.id)
    try {
      const id = await api.useFoundRuntime(runtime.id)
      await onInstalled({ id, tag: '', unchanged: false }, true)
      setMessage({ error: false, text: `${runtime.name} is ready and selected, with its saves. Press Play to start it.` })
    } catch (error) {
      setMessage({ text: String(error), error: true })
    } finally {
      setInstalling(null)
      void look()
      void load()
    }
  }

  // Trust is given once for each project: before the first install or build,
  // and again when the project of an installed runtime moved.
  const known = (runtime: CatalogRuntime) => Boolean(runtime.installed && !runtime.movedFrom)
  const start = (runtime: CatalogRuntime, build: boolean) => {
    setBuilding(null)
    if (known(runtime) && !runtime.missing) void install(runtime, build, false)
    else setConfirming({ runtime, build })
  }

  /** Packages were installed by hand meanwhile. */
  const lookAgain = async () => {
    const runtimes = await api.runtimeCatalog().catch(() => null)
    if (!runtimes) return
    setCatalog(runtimes)
    setConfirming(question => {
      const runtime = runtimes.find(item => item.id === question?.runtime.id)
      return question && runtime ? { ...question, runtime } : null
    })
  }

  const removeBuildFiles = async (runtime: CatalogRuntime) => {
    setMessage(null)
    try {
      const freed = await api.removeBuildFiles(runtime.id)
      setMessage({ error: false, text: `Removed ${formatBytes(freed)} of build files from ${runtime.name}. The next update builds from scratch.` })
    } catch (error) {
      setMessage({ text: String(error), error: true })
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
  const suggests = found.some(runtime => !runtime.problem) || catalog?.some(runtime => runtime.recommended)
  const asking = confirming !== null || deleting !== null || building !== null || using !== null
  return <section className="panel padded" aria-label="Install a runtime">
    <div className="section-title"><h2><Download size={18} /> Install a runtime</h2></div>
    <p className="panel-note flow">
      One click downloads the newest release of a community runtime, checks it against the SHA-256 the
      project publishes with it, and sets it up. PengVIn is built from its signed source on this computer, and others can be. VI Launcher does not review these projects.
    </p>
    {message && <Notice error={message.error}>{message.text}</Notice>}
    {!catalog && !message && <p className="panel-note">Reading the runtime list…</p>}
    <div className="setting-list runtime-catalog">
      {found.map(runtime => <div className="setting-row" key={`found-${runtime.id}`}>
        <div>
          <strong>{runtime.name}<span className="status-chip good tag">Found on this computer</span></strong>
          <p>{runtime.problem ?? `A native Linux runtime, already installed in ${runtime.root}. It is used there with its saves and settings; nothing in that folder is changed. Mods come from the Mods page.`}</p>
        </div>
        {!runtime.problem && <span className="actions">
          <BusyButton size="sm" busy={installing === runtime.id} disabled={busy || asking} onClick={() => setUsing(runtime)}>
            <Check /> Use {runtime.name}
          </BusyButton>
        </span>}
      </div>)}
      {catalog?.map(runtime => {
        const ended = runtime.retired ?? runtime.unavailable
        return <div className="setting-row" key={runtime.id}>
          <div>
            <strong>{runtime.name}{runtime.installed && <span className="status-chip good tag">{runtime.installed.tag}{runtime.installed.built ? ' · built' : ''}</span>}
              {ended && <span className="status-chip attention tag">No longer available</span>}
              {runtime.recommended && <span className="status-chip good tag">Recommended for this computer</span>}</strong>
            {runtime.recommended && <p>{runtime.recommended}</p>}
            <p>{ended ?? `${runtime.summary}${runtime.note ? ` ${runtime.note}` : ''}`}</p>
            {runtime.installed?.sourceWarning && <p className="source-warning" role="note" aria-label={`Source of ${runtime.name}`}>
              <ShieldAlert size={14} aria-hidden /> {runtime.installed.sourceWarning}
            </p>}
            {!ended && runtime.installed?.extrasWarning && <p className="source-warning" role="note" aria-label={`Missing files of ${runtime.name}`}>
              <TriangleAlert size={14} aria-hidden /> {runtime.installed.extrasWarning}
            </p>}
            {!ended && Boolean(runtime.unmet?.length) && <p className="source-warning" role="note" aria-label={`Requirements of ${runtime.name}`}>
              <TriangleAlert size={14} aria-hidden /> It needs {runtime.unmet?.join(' and ')}, which this computer does not have.
            </p>}
            {!ended && <WebLink className="catalog-link" href={runtime.url} onError={text => setMessage({ text, error: true })}>
              {runtime.url.replace('https://', '')} <ExternalLink size={12} aria-hidden />
            </WebLink>}
            {installing === runtime.id && <InstallState progress={progress}
              onCancel={cancellable ? () => void api.cancelRuntimeInstall().catch(error => setMessage({ text: String(error), error: true })) : undefined} />}
          </div>
          <span className="actions">
            {!runtime.retired && <BusyButton size="sm" variant={runtime.installed || ended || (suggests && !runtime.recommended) ? 'outline' : 'default'} busy={installing === runtime.id}
              disabled={busy || asking} aria-label={ended ? `Try ${runtime.name} again` : `${runtime.installed ? 'Update' : 'Install'} ${runtime.name}`}
              onClick={() => start(runtime, Boolean(runtime.cost ?? runtime.installed?.built))}>
              {ended ? <><RefreshCw /> Try again</> : runtime.installed ? <><RefreshCw /> Update</> : <><Download /> Install</>}
            </BusyButton>}
            {!ended && runtime.buildable && !runtime.installed?.built && <Button size="sm" variant="outline" aria-label={`Build ${runtime.name} from source`}
              disabled={busy || asking} onClick={() => setBuilding(runtime)}>
              <Hammer /> Build from source
            </Button>}
            {runtime.installed?.built && <Button size="sm" variant="ghost" aria-label={`Remove build files of ${runtime.name}`}
              disabled={busy || asking} onClick={() => void removeBuildFiles(runtime)}>
              Remove build files
            </Button>}
            {(runtime.installed || runtime.present) && <Button size="sm" variant="ghost" aria-label={`Delete ${runtime.name}`}
              disabled={busy || asking} onClick={() => setDeleting(runtime)}>
              <Trash2 /> Delete
            </Button>}
          </span>
        </div>
      })}
    </div>
    {using && <TrustWarning name={using.name} confirm="I trust it, use it"
      onConfirm={() => void use(using)} onCancel={() => setUsing(null)} />}
    {building && <div ref={bringIntoView} className="install-warning" role="alertdialog" aria-label={`Build ${building.name} from source?`}>
      <Hammer size={20} aria-hidden />
      <div>
        <strong>Build {building.name} from source</strong>
        <p>
          VI Launcher downloads {building.name}'s source for its newest release and runs the project's own build script on
          this computer. Nothing is taken from the release package. The build needs Rust (rustup), clang, lld, llvm,
          cargo-xwin and directx-shader-compiler; cargo-xwin accepts Microsoft's SDK license and downloads it. It takes a
          while and uses several GB.
          {building.buildFetches && ' NVIDIA DLSS and AMD FSR are downloaded from NVIDIA and AMD and checked against pinned SHA-256 digests.'}
        </p>
        <div className="actions">
          <Button size="sm" onClick={() => start(building, true)}>Build {building.name}</Button>
          <Button size="sm" variant="ghost" onClick={() => setBuilding(null)}>Cancel</Button>
        </div>
      </div>
    </div>}
    {confirming && known(confirming.runtime) && <div ref={bringIntoView} className="install-warning" role="alertdialog" aria-label={`Update ${confirming.runtime.name}?`}>
      <Download size={20} aria-hidden />
      <div>
        <strong>{confirming.runtime.name} needs something more</strong>
        <NeedsNote missing={confirming.runtime.missing} />
        <div className="actions">
          {byHand(confirming.runtime.missing)
            ? <Button size="sm" onClick={() => void lookAgain()}>Look again</Button>
            : <Button size="sm" onClick={() => void install(confirming.runtime, confirming.build, false)}>
              {confirming.build && !confirming.runtime.cost ? 'Build' : 'Update'}
            </Button>}
          <Button size="sm" variant="ghost" onClick={() => setConfirming(null)}>Cancel</Button>
        </div>
      </div>
    </div>}
    {confirming && !known(confirming.runtime) && <TrustWarning name={confirming.runtime.name} url={confirming.runtime.url}
      movedFrom={confirming.runtime.installed && confirming.runtime.movedFrom}
      unmet={confirming.runtime.unmet}
      cost={confirming.runtime.cost}
      missing={confirming.runtime.missing}
      onLookAgain={() => void lookAgain()}
      confirm={confirming.build && !confirming.runtime.cost ? 'I trust it, build' : 'I trust it, install'}
      onConfirm={() => void install(confirming.runtime, confirming.build, true)} onCancel={() => setConfirming(null)} />}
    {deleting && <div ref={bringIntoView} className="install-warning" role="alertdialog" aria-label={`Delete ${deleting.name}?`}>
      <Trash2 size={20} aria-hidden />
      <div>
        <strong>Delete {deleting.name}{deleting.cost ? '' : ' and everything in its folder'}?</strong>
        <p>
          {deleting.cost
            ? 'This removes the program, its build files and its menu entries. Its saves, settings and mods stay.'
            : 'This removes the runtime with its saves, settings, Proton prefix and caches. It cannot be undone. Backups of its saves stay on the Saves page until you delete them there.'}
        </p>
        <div className="actions">
          <Button size="sm" variant="danger" onClick={() => void remove(deleting)}>Delete {deleting.name}</Button>
          <Button size="sm" variant="ghost" onClick={() => setDeleting(null)}>Cancel</Button>
        </div>
      </div>
    </div>}
  </section>
}

/** A question opens below the list, so it may start outside the window. */
function bringIntoView(question: HTMLElement | null) {
  question?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' })
}

/**
 * The one confirmation before a runtime first runs: nobody reviewed it, it
 * runs with the user's permissions, and the user must make sure it is safe.
 */
export function TrustWarning({ name, url, movedFrom, unmet, cost, missing, confirm, onConfirm, onLookAgain, onCancel }: {
  name: string; url?: string; movedFrom?: string | null; unmet?: string[]; cost?: string | null; missing?: Missing | null
  confirm: string; onConfirm: () => void; onLookAgain?: () => void; onCancel: () => void
}) {
  return <div ref={bringIntoView} className="install-warning" role="alertdialog" aria-label={`Trust ${name}?`}>
    <ShieldAlert size={20} aria-hidden />
    <div>
      <strong>Make sure {name} is safe before you use it</strong>
      {movedFrom && <p>
        Your copy came from {movedFrom.replace('https://', '')}. Updates now come from another page.
      </p>}
      {Boolean(unmet?.length) && <p>
        The newest version needs {unmet?.join(' and ')}, which this computer does not have. It will probably not start.
        {movedFrom && ' It replaces the version you have.'}
      </p>}
      <p>
        Nobody reviewed this runtime for you. It runs with your user's permissions and can read and change your files.
        {url ? <> Look at <WebLink href={url}>{url.replace('https://', '')}</WebLink> and continue</> : ' Continue'} only
        if you trust where it comes from. Play will not ask again.
      </p>
      {cost && <p>{cost} You can go on using this computer, or cancel, at any time.</p>}
      <NeedsNote missing={missing} along />
      <div className="actions">
        {byHand(missing)
          ? <Button size="sm" onClick={onLookAgain}>Look again</Button>
          : <Button size="sm" onClick={onConfirm}>{confirm}</Button>}
        <Button size="sm" variant="ghost" onClick={onCancel}>Cancel</Button>
      </div>
    </div>
  </div>
}
