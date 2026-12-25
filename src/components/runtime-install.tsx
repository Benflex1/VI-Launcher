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
 *
 * With `suggest`, the question about the one to take on this computer is open
 * from the start, and the list comes when the user wants another one.
 */
export function InstallRuntimes({ disabled, suggest = false, onBusy, onInstalled, onDeleted }: {
  disabled: boolean
  suggest?: boolean
  /** An install or a build began or ended. */
  onBusy?: (busy: boolean) => void
  onInstalled: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
  onDeleted?: () => Promise<void> | void
}) {
  const [catalog, setCatalog] = useState<CatalogRuntime[] | null>(null)
  const [found, setFound] = useState<FoundRuntime[]>([])
  const [looked, setLooked] = useState(false)
  const [suggesting, setSuggesting] = useState(suggest)
  const [chosen, setUsing] = useState<FoundRuntime | null>(null)
  const [asked, setConfirming] = useState<Question | null>(null)
  const [deleting, setDeleting] = useState<CatalogRuntime | null>(null)
  const [installing, setInstalling] = useState<string | null>(null)
  const [cancellable, setCancellable] = useState(false)
  const progress = useInstallProgress(cancellable)
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null)

  const load = () => api.runtimeCatalog().then(setCatalog).catch(error => setMessage({ text: String(error), error: true }))
  const look = () => api.foundRuntimes().then(setFound).catch(() => undefined).finally(() => setLooked(true))
  useEffect(() => {
    void load()
    void look()
    api.refreshRuntimeCatalog().then(changed => { if (changed) void load() }).catch(() => undefined)
  }, [])

  // What is on this computer already comes before a download.
  const usable = suggesting && looked && catalog ? found.find(runtime => !runtime.problem) : undefined
  const best = suggesting && looked && !usable
    ? catalog?.find(runtime => runtime.recommended && !runtime.installed && !runtime.retired && !runtime.unavailable) : undefined
  const using = chosen ?? usable ?? null
  const confirming: Question | null = asked ?? (best ? { runtime: best, build: Boolean(best.cost), source: false } : null)
  const reading = suggesting && !(looked && catalog) && !message
  const suggested = Boolean(usable ?? best)
  /** The question is answered, or the user wants to see the others. */
  const close = () => {
    setSuggesting(false)
    setConfirming(null)
    setUsing(null)
  }

  const install = async (question: Question, trusted: boolean) => {
    const { runtime, build } = question
    close()
    setMessage(null)
    onBusy?.(true)
    setInstalling(runtime.id)
    setCancellable(true)
    try {
      const outcome = await (build ? api.buildRuntime : api.installRuntime)(runtime.id, runtime.url, trusted, needed(question)?.command)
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
      onBusy?.(false)
      void load()
    }
  }

  const use = async (runtime: FoundRuntime) => {
    close()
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
  const start = (question: Question) => {
    if (known(question.runtime) && !question.source && !needed(question)) void install(question, false)
    else setConfirming(question)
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
      setMessage({ error: false, text: `Removed ${formatBytes(freed)} of build files from ${runtime.name}. The next build starts over.` })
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
  const asking = confirming !== null || deleting !== null || using !== null
  return <section className="panel padded" aria-label="Install a runtime">
    <div className="section-title"><h2><Download size={18} /> {suggested ? 'Runtime' : 'Install a runtime'}</h2>
      {suggested && <span className="good">{usable ? 'Found on this computer' : 'Recommended for this computer'}</span>}</div>
    {suggested && <p className="panel-note flow">{usable ? foundNote(usable) : `${best?.summary} ${best?.recommended}`}</p>}
    {!suggested && !reading && <p className="panel-note flow">
      One click downloads the newest release of a community runtime, checks it against the SHA-256 the
      project publishes with it, and sets it up. PengVIn is built from its signed source on this computer, and others can be. VI Launcher does not review these projects.
    </p>}
    {message && <Notice error={message.error}>{message.text}</Notice>}
    {(reading || !catalog) && !message && <p className="panel-note">Reading the runtime list…</p>}
    {!suggested && !reading && <div className="setting-list runtime-catalog">
      {found.map(runtime => <div className="setting-row" key={`found-${runtime.id}`}>
        <div>
          <strong>{runtime.name}<span className="status-chip good tag">Found on this computer</span></strong>
          <p>{runtime.problem ?? foundNote(runtime)}</p>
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
              onClick={() => start({ runtime, build: Boolean(runtime.cost ?? runtime.installed?.built), source: false })}>
              {ended ? <><RefreshCw /> Try again</> : runtime.installed ? <><RefreshCw /> Update</> : <><Download /> Install</>}
            </BusyButton>}
            {!ended && runtime.buildCost && !runtime.installed?.built && <Button size="sm" variant="outline" aria-label={`Build ${runtime.name} from source`}
              disabled={busy || asking} onClick={() => start({ runtime, build: true, source: true })}>
              <Hammer /> Build from source
            </Button>}
            {runtime.buildFiles && <Button size="sm" variant="ghost" aria-label={`Remove build files of ${runtime.name}`}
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
    </div>}
    {using && <TrustWarning name={using.name} confirm="I trust it, use it" cancel={suggested ? 'Choose another' : undefined}
      onConfirm={() => void use(using)} onCancel={close} />}
    {confirming && known(confirming.runtime) && <div ref={bringIntoView} className="install-warning" role="alertdialog"
      aria-label={confirming.source ? `Build ${confirming.runtime.name} from source?` : `Update ${confirming.runtime.name}?`}>
      {confirming.source ? <Hammer size={20} aria-hidden /> : <Download size={20} aria-hidden />}
      <div>
        <strong>{confirming.source ? `Build ${confirming.runtime.name} from source` : `${confirming.runtime.name} needs something more`}</strong>
        {confirming.source && <p>{confirming.runtime.buildCost} It replaces the version you have; saves and settings stay.</p>}
        <NeedsNote missing={needed(confirming)} along={confirming.source} />
        <div className="actions">
          {byHand(needed(confirming))
            ? <Button size="sm" onClick={() => void lookAgain()}>Look again</Button>
            : <Button size="sm" onClick={() => void install(confirming, false)}>{confirming.build && !confirming.runtime.cost ? 'Build' : 'Update'}</Button>}
          <Button size="sm" variant="ghost" onClick={() => setConfirming(null)}>Cancel</Button>
        </div>
      </div>
    </div>}
    {confirming && !known(confirming.runtime) && <TrustWarning name={confirming.runtime.name} url={confirming.runtime.url}
      movedFrom={confirming.runtime.installed && confirming.runtime.movedFrom}
      unmet={confirming.runtime.unmet}
      cost={confirming.source ? confirming.runtime.buildCost : confirming.runtime.cost}
      missing={needed(confirming)}
      onLookAgain={() => void lookAgain()}
      confirm={confirming.build && !confirming.runtime.cost ? 'I trust it, build' : 'I trust it, install'}
      cancel={suggested ? 'Choose another' : undefined}
      onConfirm={() => void install(confirming, true)} onCancel={close} />}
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

/** What the user is asked about. `source`: they want this runtime built, which
 * is otherwise downloaded. */
type Question = { runtime: CatalogRuntime; build: boolean; source: boolean }

const needed = ({ runtime, source }: Question) => source ? runtime.buildMissing : runtime.missing

const foundNote = (runtime: FoundRuntime) =>
  `A native Linux runtime, already installed in ${runtime.root}. It is used there with its saves and settings; nothing in that folder is changed. Mods come from the Mods page.`

/** A question opens below the list, so it may start outside the window. */
function bringIntoView(question: HTMLElement | null) {
  question?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' })
}

/**
 * The one confirmation before a runtime first runs: nobody reviewed it, it
 * runs with the user's permissions, and the user must make sure it is safe.
 */
export function TrustWarning({ name, url, movedFrom, unmet, cost, missing, confirm, cancel = 'Cancel', onConfirm, onLookAgain, onCancel }: {
  name: string; url?: string; movedFrom?: string | null; unmet?: string[]; cost?: string | null; missing?: Missing | null
  confirm: string; cancel?: string; onConfirm: () => void; onLookAgain?: () => void; onCancel: () => void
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
        <Button size="sm" variant="ghost" onClick={onCancel}>{cancel}</Button>
      </div>
    </div>
  </div>
}
