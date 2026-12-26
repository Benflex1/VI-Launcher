import { Download } from 'lucide-react'
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { api, type CatalogRuntime, type FoundRuntime, type InstallOutcome, type Missing, type Runtime, type RuntimeVersion } from '@/lib/api'
import { Button } from './ui/button'
import { byHand, InstallState, NeedsNote, useInstallProgress } from './needs'
import { formatBytes, State, WebLink } from './shared'
import { listing, rich, said, t } from '@/lib/language'

/** What the user is asked before something happens to a runtime. `source`: they
 * want this one built, which is otherwise downloaded. Without a `chosen` version
 * it is the newest; `stays` keeps the runtime on that one. */
export type Question =
  | { kind: 'install'; runtime: CatalogRuntime; build: boolean; source: boolean; chosen?: { version: RuntimeVersion; stays: boolean } }
  | { kind: 'use'; runtime: FoundRuntime }
  | { kind: 'delete'; runtime: CatalogRuntime }
  | { kind: 'remove'; runtime: Runtime; trash: boolean }

export type RuntimeInstalls = ReturnType<typeof useRuntimeInstalls>

/** What gets a listed runtime: most are downloaded, some are always built. */
export const toInstall = (runtime: CatalogRuntime): Question =>
  ({ kind: 'install', runtime, build: Boolean(runtime.cost ?? runtime.installed?.built), source: false })

/** What brings an installed one up to date: the newest version that is known. */
export const toUpdate = (runtime: CatalogRuntime): Extract<Question, { kind: 'install' }> => {
  const newest = runtime.newer?.[0]
  return { kind: 'install', runtime, build: Boolean(runtime.cost ?? runtime.installed?.built), source: false,
    chosen: newest && { version: { ...newest, here: null }, stays: false } }
}

const needed = (question: Question | null) =>
  question?.kind !== 'install' ? null : question.source ? question.runtime.buildMissing : question.runtime.missing

/** Trust is given once for each project: before the first install or build, and
 * again when the project of an installed runtime moved. */
const known = (runtime: CatalogRuntime) => Boolean(runtime.installed && !runtime.movedFrom)

/**
 * The community runtimes that can be installed and the one install that can
 * run. The app holds it, so an install goes on while other pages are open.
 *
 * Each install takes the project's newest release; some runtimes can be built
 * from source on this computer instead. What a runtime needs and this computer
 * lacks comes along: the question names it. An update asks only when there is
 * something like that.
 */
export function useRuntimeInstalls({ say, onInstalled, onDeleted }: {
  /** Tells the user how it ended, wherever they are. */
  say: (text: string, error?: boolean) => void
  onInstalled: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
  onDeleted: () => Promise<void> | void
}) {
  /** Null until it was read. */
  const [catalog, setCatalog] = useState<CatalogRuntime[] | null>(null)
  /** Runtimes another installer put on this computer. Null until it was looked for them. */
  const [found, setFound] = useState<FoundRuntime[] | null>(null)
  const [question, setQuestion] = useState<Question | null>(null)
  const [installing, setInstalling] = useState<string | null>(null)
  const [cancellable, setCancellable] = useState(false)
  const progress = useInstallProgress(cancellable)

  /** The list again, without a word when that fails. */
  const read = useCallback(() => api.runtimeCatalog().then(setCatalog).catch(() => undefined), [])
  const load = () => api.runtimeCatalog().then(setCatalog).catch(error => say(String(error), true))
  const look = () => api.foundRuntimes().then(setFound).catch(() => setFound([]))

  /** Shows the known list at once and refreshes it in the background. */
  const open = () => {
    setQuestion(null)
    void load()
    void look()
    api.refreshRuntimeCatalog().then(changed => { if (changed) void load() }).catch(() => undefined)
  }

  /** Does the work for one runtime; whatever happens, the lists are read again. */
  const work = async (id: string, action: () => Promise<string>, canCancel = false, tell = say) => {
    setQuestion(null)
    setInstalling(id)
    setCancellable(canCancel)
    try {
      tell(await action())
    } catch (error) {
      tell(String(error), true)
    } finally {
      setInstalling(null)
      setCancellable(false)
      void look()
      void load()
    }
  }

  /** Something that is done at once. */
  const settle = async (action: () => Promise<string>) => {
    try {
      say(await action())
    } catch (error) {
      say(String(error), true)
    }
    await load()
  }

  const install = (question: Extract<Question, { kind: 'install' }>, trusted: boolean, tell = say) => work(question.runtime.id, async () => {
    const { runtime, build, chosen } = question
    const command = needed(question)?.command
    const outcome = await (chosen ? api.installRuntime(runtime.id, runtime.url, trusted, command, chosen.version.id, chosen.stays)
      : (build ? api.buildRuntime : api.installRuntime)(runtime.id, runtime.url, trusted, command))
    await onInstalled(outcome, !runtime.installed)
    if (chosen) return [t('{runtime} {tag} is installed.', { runtime: runtime.name, tag: outcome.tag }), chosen.stays && t('You stay on it until you want updates again.')].filter(Boolean).join(' ')
    const values = { runtime: runtime.name, tag: outcome.tag }
    if (outcome.unchanged) return t('{runtime} {tag} is the newest release and already installed.', values)
    const done = build
      ? runtime.installed ? t('{runtime} {tag} is built and installed.', values) : t('{runtime} {tag} is built and installed and selected.', values)
      : runtime.installed ? t('{runtime} {tag} is installed.', values) : t('{runtime} {tag} is installed and selected.', values)
    return `${done} ${t('Press Play to start it.')}`
  }, true, tell)

  return {
    catalog, found, question, installing, progress, open, read,
    /** To the newest version that is known, for a runtime that needs no answer. */
    update: (runtime: CatalogRuntime, tell: typeof say) => install(toUpdate(runtime), false, tell),
    /** Asks, unless there is nothing to decide. */
    ask: (question: Question) => {
      if (question.kind === 'install' && known(question.runtime) && !question.source && !needed(question)) void install(question, false)
      else setQuestion(question)
    },
    dismiss: () => setQuestion(null),
    /** The answer to a question is yes. */
    accept: (question: Question) => {
      const { runtime } = question
      if (question.kind === 'install') void install(question, !known(question.runtime))
      else if (question.kind === 'use') void work(runtime.id, async () => {
        const id = await api.useFoundRuntime(runtime.id)
        await onInstalled({ id, tag: '', unchanged: false }, true)
        return t('{runtime} is ready and selected, with its saves. Press Play to start it.', { runtime: runtime.name })
      })
      else if (question.kind === 'remove') void work(runtime.id, async () => {
        const other = await api.removeRuntime(runtime.id, question.runtime.root, question.trash)
        await onDeleted()
        return [question.trash ? t('{runtime} was moved to the trash.', { runtime: runtime.name }) : t('{runtime} was removed from Pierhead.', { runtime: runtime.name }),
          other && t('Your copy in {folder} is used now.', { folder: other })].filter(Boolean).join(' ')
      })
      else void work(runtime.id, async () => {
        await api.deleteRuntime(runtime.id, runtime.name)
        await onDeleted()
        return t('{runtime} was deleted.', { runtime: runtime.name })
      })
    },
    /** Packages were installed by hand meanwhile. */
    lookAgain: async () => {
      const runtimes = await api.runtimeCatalog().catch(() => null)
      if (!runtimes) return
      setCatalog(runtimes)
      setQuestion(question => {
        const runtime = question?.kind === 'install' && runtimes.find(item => item.id === question.runtime.id)
        return runtime ? { ...question, runtime } as Question : question
      })
    },
    cancel: cancellable ? () => void api.cancelRuntimeInstall().catch(error => say(String(error), true)) : undefined,
    removeBuildFiles: (runtime: CatalogRuntime) => settle(async () =>
      t('Removed {size} of build files from {runtime}. The next build starts over.', { size: formatBytes(await api.removeBuildFiles(runtime.id)), runtime: runtime.name })),
    goBack: (runtime: CatalogRuntime) => work(runtime.id, async () => {
      const version = await api.goBackRuntime(runtime.id)
      await onInstalled({ id: runtime.id, tag: version, unchanged: false }, false)
      return t('{runtime} is back on {version}. You stay on it until you want updates again.', { runtime: runtime.name, version })
    }),
    stay: (runtime: CatalogRuntime, stays: boolean) => settle(async () => {
      await api.setRuntimeStays(runtime.id, stays)
      return stays ? t('{runtime} stays on {tag}.', { runtime: runtime.name, tag: runtime.installed?.tag }) : t('{runtime} gets updates again.', { runtime: runtime.name })
    }),
    removePrevious: (runtime: CatalogRuntime) => settle(async () =>
      t('Deleted {runtime} {version} and freed {size}.', { runtime: runtime.name, version: runtime.previous, size: formatBytes(await api.removePreviousVersion(runtime.id)) })),
  }
}

export const foundNote = (runtime: FoundRuntime) =>
  t('A native Linux runtime, already installed in {folder}. It is used there with its saves and settings; nothing in that folder is changed. Mods come from the Mods page.', { folder: runtime.root })

/** The question in the place of the buttons that led to it. */
export function InstallQuestion({ question, installs, cancel = t('Cancel'), onCancel }: {
  question: Question; installs: RuntimeInstalls; cancel?: string; onCancel: () => void
}) {
  const { runtime } = question
  const missing = needed(question)
  const yes = () => installs.accept(question)
  const answers = (accept: string) => <div className="actions">
    {byHand(missing) ? <Button onClick={() => void installs.lookAgain()}>{t('Look again')}</Button> : <Button onClick={yes}>{accept}</Button>}
    <Button variant="quiet" onClick={onCancel}>{cancel}</Button>
  </div>
  if (question.kind === 'use') return <TrustWarning name={runtime.name}>{answers(t('I trust it, use it'))}</TrustWarning>
  if (question.kind === 'delete') return <div className="question" role="alertdialog" aria-label={t('Delete {runtime}?', { runtime: runtime.name })}>
    <strong>{question.runtime.cost ? t('Delete {runtime}?', { runtime: runtime.name }) : t('Delete {runtime} and everything in its folder?', { runtime: runtime.name })}</strong>
    <p>{question.runtime.cost
      ? t('This removes the program, its build files and its menu entries. Its saves, settings and mods stay; its mod profiles are deleted.')
      : t('This removes the runtime with its saves, settings, mod profiles, Proton prefix and caches. It cannot be undone. Backups of its saves stay on the Saves page until you delete them there.')}</p>
    <div className="actions">
      <Button variant="danger" onClick={yes}>{t('Delete {runtime}', { runtime: runtime.name })}</Button>
      <Button variant="quiet" onClick={onCancel}>{cancel}</Button>
    </div>
  </div>
  if (question.kind === 'remove') {
    const { runtime, trash } = question
    const title = trash ? t('Move {runtime} to the trash?', { runtime: runtime.name }) : t('Remove {runtime} from Pierhead?', { runtime: runtime.name })
    return <div className="question" role="alertdialog" aria-label={title}>
      <strong>{title}</strong>
      {trash
        ? <p>{rich('Its whole folder goes to the trash, with the saves and settings in it: {folder}', { folder: <span className="mono">{runtime.root}</span> })}</p>
        : <p>{rich('Its folder stays as it is, with its saves: {folder}', { folder: <span className="mono">{runtime.root}</span> })}</p>}
      <p>{t('Pierhead forgets its graphics settings and deletes its mod profiles. Your mods and the backups of its saves stay.')}</p>
      <div className="actions">
        <Button variant="danger" onClick={yes}>{trash ? t('Move to the trash') : t('Remove')}</Button>
        <Button variant="quiet" onClick={onCancel}>{cancel}</Button>
      </div>
    </div>
  }
  const { build, source, chosen } = question
  const { cost, buildCost, installed, movedFrom, unmet, url } = question.runtime
  if (known(question.runtime)) return <div className="question" role="alertdialog"
    aria-label={source ? t('Build {runtime} from source?', { runtime: runtime.name }) : t('Update {runtime}?', { runtime: runtime.name })}>
    <strong>{source ? t('Build {runtime} from source', { runtime: runtime.name }) : t('{runtime} needs something more', { runtime: runtime.name })}</strong>
    {source && <p>{said(buildCost ?? '')} {t('It replaces the version you have; saves and settings stay.')}</p>}
    <NeedsNote missing={missing} along={source} />
    {answers(build && !cost ? t('Build') : chosen ? t('Install') : t('Update'))}
  </div>
  return <TrustWarning name={runtime.name} url={url} movedFrom={installed && movedFrom} unmet={unmet} cost={source ? buildCost : cost} missing={missing}>
    {answers(build && !cost ? t('I trust it, build') : t('I trust it, install'))}
  </TrustWarning>
}

/**
 * The one confirmation before a runtime first runs: nobody reviewed it, it
 * runs with the user's permissions, and the user must make sure it is safe.
 * The children are the answers.
 */
export function TrustWarning({ name, url, movedFrom, unmet, cost, missing, children }: {
  name: string; url?: string; movedFrom?: string | null; unmet?: string[]; cost?: string | null; missing?: Missing | null
  children: ReactNode
}) {
  return <div className="question" role="alertdialog" aria-label={t('Trust {name}?', { name })}>
    <strong>{t('Make sure {name} is safe before you use it', { name })}</strong>
    {movedFrom && <p>{t('Your copy came from {url}. Updates now come from another page.', { url: movedFrom.replace('https://', '') })}</p>}
    {Boolean(unmet?.length) && <p>{t('The newest version needs {what}, which this computer does not have. It will probably not start.', { what: listing(unmet?.map(said) ?? []) })}
      {movedFrom && <> {t('It replaces the version you have.')}</>}
    </p>}
    <p>
      {t("Nobody reviewed this runtime for you. It runs with your user's permissions and can read and change your files.")} {url
        ? rich('Look at {page} and continue only if you trust where it comes from. Play will not ask again.', { page: <WebLink href={url}>{url.replace('https://', '')}</WebLink> })
        : t('Continue only if you trust where it comes from. Play will not ask again.')}
    </p>
    {cost && <p>{said(cost)} {t('You can go on using this computer, or cancel, at any time.')}</p>}
    <NeedsNote missing={missing} along />
    {children}
  </div>
}

/**
 * The runtime of the first run. The one to take on this computer comes with its
 * question open, one that is here already before a download. The others are
 * shown when the user wants another one.
 */
export function FirstRuntime({ installs, disabled }: { installs: RuntimeInstalls; disabled: boolean }) {
  const { catalog, found, installing } = installs
  const [another, setAnother] = useState(false)
  useEffect(() => installs.open(), [])
  if (installing) return <section className="section" aria-label={t('Install a runtime')}>
    <h2>{catalog?.find(runtime => runtime.id === installing)?.name ?? t('Runtime')}</h2>
    <InstallState progress={installs.progress} onCancel={installs.cancel} />
  </section>
  if (!catalog || !found) return <section className="section" aria-label={t('Install a runtime')}><p className="text">{t('Reading the runtime list…')}</p></section>
  const usable = found.find(runtime => !runtime.problem)
  const best = catalog.find(runtime => runtime.recommended && !runtime.installed && !runtime.retired && !runtime.unavailable)
  const suggested: Question | null = another ? null : usable ? { kind: 'use', runtime: usable } : best ? toInstall(best) : null
  // Looking again keeps the question open with what is new about it.
  const question = installs.question ?? suggested
  if (question) return <section className="section" aria-label={t('Install a runtime')}>
    <div className="section-title"><h2>{question.runtime.name}</h2>
      {question.runtime === suggested?.runtime && <State tone="good">{usable ? t('Found on this computer') : t('Recommended for this computer')}</State>}</div>
    <p className="text">{question.kind === 'use' ? foundNote(question.runtime)
      : question.kind === 'install' && `${question.runtime.summary} ${question.runtime.recommended ?? ''}`}</p>
    <InstallQuestion question={question} installs={installs} cancel={t('Choose another')} onCancel={() => { setAnother(true); installs.dismiss() }} />
  </section>
  return <section className="section" aria-label={t('Install a runtime')}>
    <h2>{t('Choose a runtime')}</h2>
    <p className="text">{t('The program that runs the game. Pierhead downloads the newest release and checks it against the SHA-256 the project publishes with it.')}</p>
    <div className="rows">
      {found.map(runtime => <div className="row" key={`found-${runtime.id}`}>
        <div><strong>{runtime.name}</strong><p>{runtime.problem ?? foundNote(runtime)}</p></div>
        {!runtime.problem && <Button disabled={disabled} aria-label={t('Use {runtime}', { runtime: runtime.name })} onClick={() => installs.ask({ kind: 'use', runtime })}>{t('Use it')}</Button>}
      </div>)}
      {catalog.filter(runtime => !runtime.retired).map(runtime => <div className="row" key={runtime.id}>
        <div><strong>{runtime.name}</strong><p>{said(runtime.unavailable ?? runtime.summary)}{Boolean(runtime.unmet?.length) && <> {t('It needs {what}, which this computer does not have.', { what: listing(runtime.unmet?.map(said) ?? []) })}</>}</p></div>
        <Button variant="secondary" disabled={disabled} aria-label={t('Install {runtime}', { runtime: runtime.name })} onClick={() => installs.ask(toInstall(runtime))}><Download /> {t('Install')}</Button>
      </div>)}
    </div>
  </section>
}
