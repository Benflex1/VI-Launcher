import {
  ArrowUpCircle, Camera, CarFront, Download, Gamepad2, LoaderCircle, Music2, PanelsTopLeft, Puzzle, Search, SlidersHorizontal, Smartphone, TreePalm, Undo2, UserRound,
  UsersRound, Wrench, type LucideIcon,
} from 'lucide-react'
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject, type ReactNode } from 'react'
import { api } from '@/lib/api'
import {
  address, issueText, kindName, kindsOf, modsApi, narrow, type CatalogueCard, type CataloguePage, type CatalogueView, type Filter, type InstallationView, type Installed, type ListName, type Offer, type OfferStep, type Presence,
  type ProfileModView, type Update, type VersionNotes,
} from '@/lib/mods'
import { Button } from './ui/button'
import { Select } from './ui/menu'
import { byHand, InstallState, NeedsNote, useInstallProgress } from './needs'
import { Empty, formatBytes, formatDay, More, Notice, Page, Section, State, Toggle, WebLink } from './shared'
import { Keyed, KeyList, Markdown, Prose, Remarks } from './text'
import { listing, locale, plural, rich, said, t } from '@/lib/language'

// ───────── The one install that can run ─────────

export type ModInstalls = ReturnType<typeof useModInstalls>
type Installing = { id: string; name: string; installation: string; /** An update, and which one of how many. */ update?: [number, number] }

export const installingText = ({ name, update }: Installing) =>
  !update ? t('Installing {name}', { name }) : update[1] > 1 ? t('Updating {name}, {at} of {total}', { name, at: update[0], total: update[1] }) : t('Updating {name}', { name })

const reasons = ({ issues }: Installed, offer: Offer) =>
  issues.map(issue => issueText(issue, id => id === offer.id ? offer.name : offer.steps.find(step => step.id === id)?.name ?? id)).join(' ')
/** What the mod itself becomes: the last step. */
const change = (offer: Offer) => {
  const { version, replaces } = offer.steps[offer.steps.length - 1]
  return { version, had: replaces?.listed ? replaces.version : null }
}

/** The app holds it, so an install goes on while other pages are open. */
export function useModInstalls({ say, onInstalled }: {
  /** Tells the user how it ended, wherever they are. */
  say: (text: string, error?: boolean) => void
  /** The profile changed. Resolves to whether Play starts with mods. */
  onInstalled: () => Promise<boolean>
}) {
  const [installing, setInstalling] = useState<Installing | null>(null)
  /** Goes up when an install ended, so that a page reads its lists again. */
  const [ended, setEnded] = useState(0)
  const progress = useInstallProgress(installing !== null)
  const cancelled = useRef(false)
  const stays = (result: Installed, offer: Offer) =>
    `${t('{mod} stays on {before}, because {version} does not go with your other mods.', { mod: result.name, before: change(offer).had, version: change(offer).version })} ${reasons(result, offer)}`
  const one = async (what: Installing, install: () => Promise<void>) => {
    setInstalling(what)
    try {
      await install()
    } catch (error) {
      say(String(error), true)
    } finally {
      setInstalling(null)
      setEnded(count => count + 1)
    }
  }
  return {
    installing, progress, ended,
    install: (offer: Offer) => {
      const { version, had } = change(offer)
      return one({ id: offer.id, name: offer.name, installation: offer.installation, update: had ? [1, 1] : undefined }, async () => {
        const result = await modsApi.acceptOffer(offer)
        const withMods = await onInstalled()
        if (result.kept) say(stays(result, offer), true)
        else if (result.enabled) say(`${had ? t('{mod} is updated to {version}.', { mod: result.name, version }) : t('{mod} is installed.', { mod: result.name })} ${withMods ? t('The next Play loads it.') : t('Play starts without mods; switch them on there to use it.')}`)
        else say(`${t('{mod} is installed but stays off.', { mod: result.name })} ${reasons(result, offer)}`, true)
      })
    },
    /** A shared list: `offer` is what it was said to do for `target`. */
    installSet: (target: InstallationView, text: string, offer: Offer) => one({ id: offer.id, name: offer.name, installation: target.installationId }, async () => {
      const result = await modsApi.acceptSet(target.installationId, text, offer)
      await onInstalled()
      if (result.enabled) say(t('Installed {name} for {runtime}.', { name: result.name, runtime: target.name }))
      else say(`${t('Installed {name} for {runtime}, but not all of them are on.', { name: result.name, runtime: target.name })} ${reasons(result, offer)}`, true)
    }),
    /** One after the other. One that fails does not keep the others from theirs. */
    updateAll: async (updates: Update[], tell = say) => {
      const done: string[] = []
      const problems: string[] = []
      cancelled.current = false
      for (const [index, { offer: { id, name, installation } }] of updates.entries()) {
        if (cancelled.current) break
        setInstalling({ id, name, installation, update: [index + 1, updates.length] })
        try {
          // What came before may have changed what this one does, or done it.
          const update = (await modsApi.updates(installation)).find(update => update.offer.id === id)
          if (update && !update.plain) problems.push(t('{name} needs a look first.', { name }))
          if (update?.plain) {
            const result = await modsApi.acceptOffer(update.offer)
            if (result.kept) problems.push(stays(result, update.offer))
            else done.push(name)
          } else if (!update) done.push(name)
        } catch (error) {
          if (!cancelled.current) problems.push(`${name}: ${said(String(error))}`)
        }
      }
      try {
        await onInstalled()
      } catch (error) {
        problems.push(String(error))
      }
      const rest = updates.length - done.length - problems.length
      tell([
        done.length ? t('Updated {names}.', { names: listing(done) }) : '',
        cancelled.current && rest > 0 ? done.length ? t('Cancelled. The others are as before.') : t('Cancelled. Your mods are as before.') : '',
        ...problems,
      ].filter(Boolean).join(' '), problems.length > 0)
      setInstalling(null)
      setEnded(count => count + 1)
    },
    cancel: () => {
      cancelled.current = true
      void api.cancelRuntimeInstall().catch(error => say(String(error), true))
    },
  }
}

// ───────── The list ─────────

export type ModList = ReturnType<typeof useModList>

/**
 * The listed mods for an installation. The stored list is there at once; a
 * newer one is only looked for with `fresh`: while the user browses, or to
 * find updates for the mods they have from it.
 */
export function useModList(installation: string | null | undefined, fresh: boolean) {
  const [list, setList] = useState<CatalogueView | null>(null)
  const [looking, setLooking] = useState(false)
  const [problem, setProblem] = useState('')
  const [round, setRound] = useState(0)
  useEffect(() => {
    if (installation === undefined) return
    let current = true
    const read = async () => {
      const list = await modsApi.catalogue(installation)
      if (current) setList(list)
      return list
    }
    const look = async () => {
      setProblem('')
      setLooking(fresh)
      try {
        const { unavailable } = await read()
        // Nothing is fetched for a runtime that has no list.
        if (!fresh || unavailable) return
        if (await modsApi.refreshCatalogue(installation)) await read()
        if (current) setLooking(false)
        // They only help, so that they cannot be had is no problem of the list.
        if (current && await modsApi.refreshPictures(installation).catch(() => false)) await read()
      } catch (error) {
        if (current) setProblem(String(error))
      } finally {
        if (current) setLooking(false)
      }
    }
    void look()
    return () => { current = false }
  }, [installation, fresh, round])
  return { list, looking, problem, again: useCallback(() => setRound(round => round + 1), []) }
}

/** Updates for the mods Play loads, worked out again when one of `after` changes. */
export function useModUpdates(installation: string | null, ...after: unknown[]) {
  const [updates, setUpdates] = useState<Update[]>([])
  useEffect(() => {
    if (!installation) return
    let current = true
    // They only help; without them the page still does everything else.
    modsApi.updates(installation).catch(() => []).then(updates => { if (current) setUpdates(updates) })
    return () => { current = false }
  }, [installation, ...after])
  return updates.filter(update => update.offer.installation === installation)
}

// ───────── Pictures ─────────

type Pictured = Pick<CatalogueCard, 'list' | 'id' | 'pictures' | 'icon' | 'categories'>

/** What was fetched since the launcher started. A failure may be tried again. */
const fetched = new Map<string, Promise<string>>()
function fetchPicture({ list, id }: Pictured, index: number, size: 'small' | 'large') {
  const key = `${list}/${id}/${index}/${size}`
  const known = fetched.get(key)
  if (known) return known
  const picture = modsApi.picture(list, id, index, size)
  fetched.set(key, picture)
  picture.catch(() => fetched.delete(key))
  return picture
}

/** The first one that can be had. Authors move and delete pictures. */
async function fetchFirst(mod: Pictured) {
  for (let index = 0; ; index++) {
    try {
      return await fetchPicture(mod, index, 'small')
    } catch (error) {
      if (index + 1 >= mod.pictures) throw error
    }
  }
}

/** The address of a picture as soon as the element comes near the window;
 * `false` when there is none. Without an index it is the first one. */
function usePicture(at: RefObject<Element | null>, mod: Pictured, size: 'small' | 'large', index?: number) {
  const { list, id, pictures } = mod
  const [address, setAddress] = useState<string | null | false>(null)
  useEffect(() => {
    if (!pictures || !at.current) return
    let current = true
    const fetch = () => {
      const what = { list, id, pictures, icon: null, categories: [] }
      void (index === undefined ? fetchFirst(what) : fetchPicture(what, index, size))
        .catch(() => false as const).then(address => { if (current) setAddress(address) })
    }
    if (typeof IntersectionObserver === 'undefined') fetch()
    const watch = typeof IntersectionObserver === 'undefined' ? null : new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return
      watch?.disconnect()
      fetch()
    }, { rootMargin: '400px' })
    watch?.observe(at.current)
    return () => { current = false; watch?.disconnect() }
  }, [at, list, id, pictures, index, size])
  return pictures ? address : false
}

const symbols: Record<string, LucideIcon> = {
  gameplay: Gamepad2, vehicles: CarFront, characters: UserRound, camera: Camera, music: Music2, menus: PanelsTopLeft, trainers: SlidersHorizontal,
  tools: Wrench, coop: UsersRound, multiplayer: UsersRound, 'phone apps': Smartphone, world: TreePalm,
}
/** The first of its kinds that has a symbol. Each has a colour in the styles. */
const kindOf = (kinds: string[]) => kinds.find(kind => kind in symbols)

/** What stands for a mod without a picture: its own symbol, or that of its kind. */
function Emblem({ mod: { icon, categories } }: { mod: Pick<Pictured, 'icon' | 'categories'> }) {
  if (icon) return <img className="emblem" src={`data:image/svg+xml,${encodeURIComponent(icon)}`} alt="" />
  const Kind = symbols[kindOf(categories) ?? ''] ?? Puzzle
  return <Kind className="emblem" aria-hidden />
}

/** The first picture of a mod, or its symbol. */
export function ModPicture({ mod }: { mod: Pictured }) {
  const at = useRef<HTMLSpanElement>(null)
  const address = usePicture(at, mod, 'small')
  return <span ref={at} className="picture" aria-hidden data-emblem={address === false ? kindOf(mod.categories) ?? '' : undefined}>{address === false ? <Emblem mod={mod} /> : <Shot address={address} />}</span>
}

/** It fills its frame, unless too much of it would be cut off, as with a banner. */
function Shot({ address, alt = '' }: { address: string | null; alt?: string }) {
  const [whole, setWhole] = useState(false)
  return address && <img src={address} alt={alt} data-whole={whole || undefined} onLoad={({ currentTarget: { naturalWidth, naturalHeight } }) => {
    const shape = naturalWidth / naturalHeight
    setWhole(shape > 2.3 || shape < 1.2)
  }} />
}

/** All pictures of a mod, one of them large. Nothing for a mod without any. */
function Gallery({ mod }: { mod: CataloguePage }) {
  const [chosen, setChosen] = useState<number | null>(null)
  const [gone, setGone] = useState<number[]>([])
  const there = Array.from({ length: mod.pictures }, (_, index) => index).filter(index => !gone.includes(index))
  const lost = useCallback((index: number) => { setGone(gone => [...gone, index]); setChosen(chosen => chosen === index ? null : chosen) }, [])
  const shown = chosen ?? there[0]
  if (shown === undefined) return null
  return <div className="gallery">
    <Large key={shown} mod={mod} index={shown} lost={lost} alt={t('{mod}, picture {at} of {total}', { mod: mod.name, at: there.indexOf(shown) + 1, total: there.length })} />
    {there.length > 1 && <div className="thumbs" role="group" aria-label={t('Pictures')}>
      {there.map((index, at) => <Thumb key={index} mod={mod} index={index} label={t('Picture {at}', { at: at + 1 })} shown={index === shown} show={() => setChosen(index)} />)}
    </div>}
  </div>
}

function Large({ mod, index, alt, lost }: { mod: CataloguePage; index: number; alt: string; lost: (index: number) => void }) {
  const at = useRef<HTMLDivElement>(null)
  const address = usePicture(at, mod, 'large', index)
  useEffect(() => { if (address === false) lost(index) }, [address, index, lost])
  return <div ref={at} className="picture picture-large"><Shot address={address || null} alt={alt} /></div>
}

function Thumb({ mod, index, label, shown, show }: { mod: CataloguePage; index: number; label: string; shown: boolean; show: () => void }) {
  const at = useRef<HTMLButtonElement>(null)
  const address = usePicture(at, mod, 'small', index)
  return <button ref={at} type="button" className="picture" aria-label={label} aria-pressed={shown} onClick={show}><Shot address={address || null} /></button>
}

// ───────── Browse ─────────

const count = (amount: number) => amount.toLocaleString(locale(), { notation: 'compact', maximumFractionDigits: 1 })
function Mark({ presence }: { presence: Presence }) {
  switch (presence) {
    case 'on': return <State tone="good">{t('Installed')}</State>
    case 'off': return <span>{t('Installed, off')}</span>
    case 'held': return <span>{t('Installed, older')}</span>
    case 'older': return <span className="newer"><ArrowUpCircle aria-hidden />{t('Update')}</span>
    case 'own': return <span>{t('Your own copy')}</span>
    case 'none': return null
  }
}

export function SearchField({ filter, change }: { filter: Filter; change: (filter: Filter) => void }) {
  return <label className="search"><Search aria-hidden />
    <input type="search" className="text-input" aria-label={t('Search mods')} placeholder={t('Search mods')} value={filter.text}
      onChange={event => change({ ...filter, text: event.target.value })} />
  </label>
}

/** Where the user was in the list before they opened a mod. */
export type Place = { id: string; top: number }

export function Browse({ mods, filter, change, presence, installing, place, open }: {
  mods: ModList
  filter: Filter
  change: (filter: Filter) => void
  presence: (card: CatalogueCard) => Presence
  /** The mod that is being installed. */
  installing: string | null
  place: RefObject<Place | null>
  open: (id: string) => void
}) {
  const { list, looking, problem, again } = mods
  const root = useRef<HTMLDivElement>(null)
  // Coming back from a mod, everything is where it was.
  useLayoutEffect(() => {
    const was = place.current
    const page = root.current?.closest('.page')
    if (!was || !page || !list) return
    page.scrollTop = was.top
    root.current?.querySelector<HTMLElement>(`[data-mod="${CSS.escape(was.id)}"]`)?.focus({ preventScroll: true })
    place.current = null
  }, [list, place])

  if (!list) return problem ? <Notice error>{problem}</Notice> : <Empty title={t('Reading the list of mods…')} />
  if (list.unavailable) return <Empty title={t('No mods to browse for this runtime')}>{list.unavailable}</Empty>
  if (!list.generated) return looking
    ? <p className="state" role="status"><LoaderCircle className="spin" aria-hidden /> {t('Getting the list of mods…')}</p>
    : <div className="question"><strong>{t('The list of mods could not be read')}</strong>
      <p>{said(problem) || t('Mods from a file or a folder can be installed without it.')}</p>
      <div className="actions"><Button onClick={again}>{t('Try again')}</Button></div>
    </div>

  // Not every list counts them.
  const counted = list.mods.some(mod => mod.downloads > 0)
  const sort = !counted && filter.sort === 'popular' ? 'name' : filter.sort
  const shown = narrow(list.mods, { ...filter, sort })
  const narrowed = Boolean(filter.text.trim() || filter.kind)
  return <div ref={root} className="browse">
    <div className="filter">
      <div className="kinds" role="group" aria-label={t('Kind')}>
        {['', ...kindsOf(list.mods)].map(kind => <button key={kind} type="button" aria-pressed={filter.kind === kind}
          onClick={() => change({ ...filter, kind })}>{kind ? kindName(kind) : t('All')}</button>)}
      </div>
      <Select<Filter['sort']> label={t('Sort by')} value={sort} onChange={sort => change({ ...filter, sort })} options={[
        ...counted ? [{ value: 'popular' as const, label: t('Most downloaded') }] : [],
        { value: 'new', label: t('Newest') },
        { value: 'name', label: t('Name') },
      ]} />
    </div>
    {problem && <Notice>{rich('There may be newer mods: {problem} {again}', { problem: said(problem), again: <button type="button" className="link" onClick={again}>{t('Try again')}</button> })}</Notice>}
    <p className="sr-only" role="status">{plural(shown.length, '{count} mod', '{count} mods')}</p>
    {shown.length ? <ul className="mods">
      {shown.map(mod => <li key={mod.id}>
        <button type="button" className="mod" data-mod={mod.id} onClick={() => {
          place.current = { id: mod.id, top: root.current?.closest('.page')?.scrollTop ?? 0 }
          open(mod.id)
        }}>
          <ModPicture mod={mod} />
          <strong>{mod.name}</strong>
          <span className="mod-summary">{mod.summary}</span>
          <span className="mod-foot"><span>{mod.author}</span>
            {installing === mod.id ? <span>{t('Installing…')}</span>
              : presence(mod) !== 'none' ? <Mark presence={presence(mod)} />
                : mod.downloads > 0 && <span title={t('{number} downloads', { number: mod.downloads.toLocaleString(locale()) })}><Download aria-hidden /><span className="sr-only">{t('Downloads:')} </span>{count(mod.downloads)}</span>}
          </span>
        </button>
      </li>)}
    </ul> : <div className="empty"><strong>{narrowed ? t('No mod matches') : t('No mods for this runtime yet')}</strong>
      <p>{narrowed ? t('Only mods that work with your runtime are listed.') : t('None of the listed mods works with it.')}</p>
      {narrowed && <Button variant="secondary" onClick={() => change({ ...filter, text: '', kind: '' })}>{t('Show all mods')}</Button>}
    </div>}
    <p className="text source">{list.list === 'native'
      ? rich('Native mods come from the list of {community} of {date}. It collects these mods and does not vouch for them. VISE scripts come from aVIary when its signed list is available.', { community: <WebLink href="https://git.gtahub.st/pengvin-community/pengvin-community-mods">{t("PengVIn's community")}</WebLink>, date: formatDay(list.generated) })
      : rich('From {list} of {date}, which its curators review and sign. Only mods that work with your runtime are shown.', { list: <WebLink href="https://github.com/CrumbleCode/aVIary-registry">{t("aVIary's list")}</WebLink>, date: formatDay(list.generated) })}</p>
  </div>
}

// ───────── One mod ─────────

const stepText = ({ name, version, author, download, built, digest, replaces }: OfferStep) => {
  const mod = `${name}${version ? ` ${version}` : ''}`
  if (replaces) {
    const old = `${name}${replaces.version ? ` ${replaces.version}` : ''}`
    if (replaces.listed) return version ? t('Updates {mod} with {version}', { mod: old, version }) : t('Updates {mod}', { mod: old })
    return version ? t('Replaces your own copy of {mod} with {version}', { mod: old, version }) : t('Replaces your own copy of {mod}', { mod: old })
  }
  if (digest) return t('Also turns on {mod}', { mod })
  return [t('Also installs {mod} by {author}', { mod, author }), download ? formatBytes(download) : built && t('built here too')].filter(Boolean).join(', ')
}

/** What an install does. `along`: the steps nobody asked for by name. */
export function OfferEffects({ offer: { steps, download, turnsOff, sharedHotkeys }, along }: { offer: Offer; along: OfferStep[] }) {
  return <ul className="what" aria-label={t('What this does')}>
    {download > 0 && <li>{steps.filter(step => step.download).length > 1 ? t('Downloads {size} in all', { size: formatBytes(download) }) : t('Downloads {size}', { size: formatBytes(download) })}</li>}
    {steps.some(step => step.built) && <li>{steps.length === 1 ? t('Builds it from source on this computer, in a container without your files. That can take some minutes')
      : steps.every(step => step.built) ? t('Builds them from source on this computer, in a container without your files. That can take some minutes')
        : t('Builds {names} from source on this computer, in a container without your files. That can take some minutes', { names: listing(steps.filter(step => step.built).map(step => step.name)) })}</li>}
    {steps.map(step => step.replaces && !along.includes(step) && <li key={step.id}>{stepText(step)}</li>)}
    {steps.map(({ id, name, homepage, replaces }) => replaces?.movedFrom &&
      <li key={id} className="warn">{t('{name} now comes from {url}, no longer from {before}', { name, url: address(homepage), before: address(replaces.movedFrom) })}</li>)}
    {along.map(step => <li key={step.id}>{stepText(step)}</li>)}
    {turnsOff.map(other => <li key={other.id} className="warn">{plural(steps.length - along.length, 'Turns off {mod}, which does not work with it', 'Turns off {mod}, which does not work with them', { mod: other.name })}</li>)}
    {sharedHotkeys.map(({ key, with: other }) => <li key={`${key}/${other}`} className="warn">{t('{key} is used by {mod} too', { key, mod: other })}</li>)}
  </ul>
}

/** What a mod can do and who has looked at it. `author`: of the one mod it is
 * about. `code`: where the user can look at it. */
export function Trust({ list, powers, author, code, say }: { list: ListName; powers: string; author?: string; code?: string | null; say?: (text: string) => void }) {
  const link = code && <WebLink href={code} onError={say}>{t('exactly this code')}</WebLink>
  return <p>{t('A mod is a program of its own.')} {powers} {list === 'native'
    ? <>{t('Nobody vouches for the mods in this list, and Pierhead does not check them.')} {!author ? t('Verify them yourself, and install them only if you trust their authors.')
      : link ? rich('Verify it yourself, for example by reading {link}, and install it only if you trust {author}.', { link, author })
        : t('Verify it yourself, and install it only if you trust {author}.', { author })}</>
    : <>{t("aVIary's curators review the list; Pierhead does not check the code.")} {author ? t('Install it only if you trust {author}.', { author }) : t('Install them only if you trust their authors.')}</>}</p>
}

/** Everything about a mod, and what installing it does before it is done. */
export function ModDetails({ id, card, installation, powers, presence, installed, installs, locked, back, manage, goBack, hold, settings, say }: {
  id: string
  card: CatalogueCard | undefined
  installation: string | null
  /** What its code may do there. */
  powers: string
  presence: Presence
  /** What Play has of it. */
  installed: ProfileModView | undefined
  installs: ModInstalls
  /** Why nothing can be installed now, or false. */
  locked: string | false
  back: { label: string; open: () => void }
  /** Shows the installed mods. */
  manage: () => void
  /** Returns to the version before the last update. */
  goBack: () => void
  /** Keeps it on its version, or not any more. */
  hold: (on: boolean) => void
  /** Links to its settings files, when it has some. */
  settings: ReactNode
  say: (text: string) => void
}) {
  const [mod, setMod] = useState<CataloguePage | null>(null)
  const [offer, setOffer] = useState<Offer | null>(null)
  const [refused, setRefused] = useState('')
  const [problem, setProblem] = useState('')
  /** Goes up to look again at what is missing. */
  const [round, setRound] = useState(0)
  const top = useRef<HTMLDivElement>(null)
  const { installing, progress, ended } = installs
  useEffect(() => { top.current?.focus({ preventScroll: true }) }, [])
  useEffect(() => {
    let current = true
    modsApi.catalogueEntry(installation, id).then(mod => { if (current) setMod(mod) }).catch(error => { if (current) setProblem(String(error)) })
    return () => { current = false }
  }, [installation, id])
  useEffect(() => {
    if (!installation || presence === 'on') return
    let current = true
    setRefused('')
    modsApi.offer(installation, id).then(offer => { if (current) setOffer(offer) }).catch(error => { if (current) { setOffer(null); setRefused(String(error)) } })
    return () => { current = false }
  }, [installation, id, presence, ended, round])

  const name = mod?.name ?? card?.name ?? id
  const main = offer?.steps.find(step => step.id === id)
  const along = offer?.steps.filter(step => step.id !== id) ?? []
  const verb = presence === 'older' || presence === 'held' ? main?.version ? t('Update to {version}', { version: main.version }) : t('Update to the newest version') : main?.digest ? t('Turn on') : t('Install')
  const versions = mod?.versions ?? []
  // Everything since the installed version is new; without one, the newest.
  const since = Math.max(1, versions.findIndex(version => version.version === installed?.version))
  const fresh = versions.slice(0, since).filter(version => version.changelog)
  const older = versions.slice(since).filter(version => version.changelog)
  const keeping = installed && presence !== 'own' && installing?.id !== id && <div className="keep">
    <Toggle checked={installed.locked} disabled={Boolean(locked) || installing !== null} onChange={event => hold(event.target.checked)}>{installed.version ? t('Stay on {version}', { version: installed.version }) : t('Stay on this version')}</Toggle>
    {installed.previous && <Button size="sm" variant="secondary" disabled={Boolean(locked) || installing !== null} onClick={goBack}><Undo2 /> {installed.previous.version ? t('Go back to {version}', { version: installed.previous.version }) : t('Go back to the version before')}</Button>}
  </div>
  return <Page title={name} back={back} layout="wide">
    {problem && <Notice error>{problem}</Notice>}
    {!mod && !problem && <Empty title={t('Reading what is known about it…')} />}
    {mod && <div ref={top} tabIndex={-1} className="mod-page" aria-label={mod.name} role="group">
      <aside className="mod-side">
        <div className="mod-install" role="group" aria-label={t('Install')}>
        {installing?.id === id ? <InstallState progress={progress} onCancel={installs.cancel} />
          : presence === 'on' ? <>
            <State tone="good">{t('Installed.')} {installed?.version ? t('Version {version}', { version: installed.version }) : ''}</State>
            <Button variant="secondary" onClick={manage}>{t('Show installed mods')}</Button>
          </> : <>
            <Button className="btn-large" disabled={!offer || byHand(offer.missing) || Boolean(locked) || installing !== null} onClick={() => { if (offer) void installs.install(offer) }}><Download /> {verb}</Button>
            {locked ? <p>{locked}</p> : installing ? <p>{t('{name} is being installed.', { name: installing.name })}</p> : null}
            {refused && <Notice>{refused}</Notice>}
            {offer && <>
              <OfferEffects offer={offer} along={along} />
              <NeedsNote missing={offer.missing} along />
              {byHand(offer.missing) && <Button variant="secondary" onClick={() => setRound(round => round + 1)}>{t('Look again')}</Button>}
              {mod.viseScript && <p>{t('VISE runs this Luau script in the game. The script listing comes from aVIary and the native VISE build comes from the PengVIn community.')}</p>}
              <Trust list={mod.list} powers={powers} author={mod.author} code={mod.code} say={say} />
            </>}
          </>}
        {keeping}
        </div>
        <dl className="facts">
          <dt>{t('By')}</dt><dd>{mod.author}</dd>
          <dt>{t('Version')}</dt><dd>{mod.version}{mod.released && `, ${formatDay(mod.released)}`}</dd>
          <dt>{t('Kind')}</dt><dd>{[...mod.categories.map(kindName), ...mod.kind === 'framework' ? [t('used by other mods')] : []].join(', ')}</dd>
          {mod.hotkeys.length > 0 && <><dt>{t('Keys')}</dt><dd className="chords">{mod.hotkeys.map(key => <span key={key}><Keyed text={key} about /></span>)}</dd></>}
          {installed && mod.list === 'native' && !mod.viseScript && <><dt>{t('Settings')}</dt><dd>{t('If it has any, in the game: Pause, Settings, PengVIn, Mods')}</dd></>}
          {settings && <><dt>{mod.list === 'native' ? t('Files') : t('Settings')}</dt><dd>{mod.list === 'native' ? rich('In {folder}', { folder: settings }) : settings}</dd></>}
          {mod.requires.length > 0 && <><dt>{t('Needs')}</dt><dd>{mod.requires.map(need => need.name).join(', ')}</dd></>}
          {mod.conflicts.length > 0 && <><dt>{t('Not with')}</dt><dd>{mod.conflicts.join(', ')}</dd></>}
          {mod.downloads > 0 && <><dt>{t('Downloads')}</dt><dd>{mod.downloads.toLocaleString(locale())}</dd></>}
          {mod.license && <><dt>{t('Licence')}</dt><dd>{mod.license}</dd></>}
          <dt>{t('Page')}</dt><dd><WebLink href={mod.homepage} onError={say}>{address(mod.homepage)}</WebLink></dd>
          {mod.code && <><dt>{t('Code')}</dt><dd><WebLink href={mod.code} onError={say}>{t('Of this version')}</WebLink></dd></>}
          {mod.upstream && <><dt>{t('Made from')}</dt><dd><WebLink href={mod.upstream} onError={say}>{address(mod.upstream)}</WebLink></dd></>}
        </dl>
      </aside>
      <div className="mod-main">
        <Gallery key={mod.id} mod={mod} />
        <div className="mod-text">
        <div className="mod-lead">
          {!mod.pictures && <span className="picture" data-emblem={kindOf(mod.categories) ?? ''} aria-hidden><Emblem mod={mod} /></span>}
          <p className="lead">{mod.summary}</p>
        </div>
        {mod.description && mod.description !== mod.summary && <Prose text={mod.description} />}
        {mod.controls && <Section title={t('Controls')}><KeyList text={mod.controls} /></Section>}
        {mod.howToUse && (mod.list === 'native' ? <Section title={t('Good to know')}><Remarks text={mod.howToUse} /></Section>
          : <Section title={t('How to use it')}><Prose text={mod.howToUse} /></Section>)}
        {fresh.map(version => <Section key={version.version} title={t('What is new in {version}', { version: version.version })} aside={fresh.length > 1 && <p>{formatDay(version.released)}</p>}>
          <Markdown text={version.changelog} />
        </Section>)}
        {older.length > 0 && <More summary={t('Earlier versions')}>
          {older.map(version => <Section key={version.version} title={version.version} aside={<p>{formatDay(version.released)}</p>}>
            <Markdown text={version.changelog} />
          </Section>)}
        </More>}
        </div>
      </div>
    </div>}
  </Page>
}

/** What the updates change, for reading before they are made. */
export function UpdateNotes({ updates }: { updates: Update[] }) {
  const noted = updates.flatMap(({ offer, notes }) => notes.filter(note => note.changelog).map(note => ({ name: offer.name, id: offer.id, ...note })))
  return noted.length > 0 && <More summary={t('What is new')}>
    {noted.map(({ id, name, version, released, changelog }: VersionNotes & { id: string; name: string }) =>
      <Section key={`${id}/${version}`} title={`${name} ${version}`} aside={<p>{formatDay(released)}</p>}><Markdown text={changelog} /></Section>)}
  </More>
}
