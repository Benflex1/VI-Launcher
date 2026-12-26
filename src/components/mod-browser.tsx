import {
  ArrowUpCircle, Camera, CarFront, Download, Gamepad2, LoaderCircle, Music2, PanelsTopLeft, Puzzle, Search, SlidersHorizontal, Smartphone, TreePalm, Undo2, UserRound,
  UsersRound, Wrench, type LucideIcon,
} from 'lucide-react'
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject, type ReactNode } from 'react'
import { api } from '@/lib/api'
import {
  address, issueText, kindName, kindsOf, listing, modsApi, narrow, type CatalogueCard, type CataloguePage, type CatalogueView, type Filter, type InstallationView, type Installed, type ListName, type Offer, type OfferStep, type Presence,
  type ProfileModView, type Update, type VersionNotes,
} from '@/lib/mods'
import { Button } from './ui/button'
import { Select } from './ui/menu'
import { byHand, InstallState, NeedsNote, useInstallProgress } from './needs'
import { Empty, formatBytes, More, Notice, Page, Section, State, Toggle, WebLink } from './shared'
import { Keyed, KeyList, Markdown, Prose, Remarks } from './text'

// ───────── The one install that can run ─────────

export type ModInstalls = ReturnType<typeof useModInstalls>
type Installing = { id: string; name: string; /** An update, and which one of how many. */ update?: [number, number] }

export const installingText = ({ name, update }: Installing) =>
  update ? `Updating ${name}${update[1] > 1 ? `, ${update[0]} of ${update[1]}` : ''}` : `Installing ${name}`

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
    `${result.name} stays on ${change(offer).had}, because ${change(offer).version} does not go with your other mods. ${reasons(result, offer)}`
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
      return one({ id: offer.id, name: offer.name, update: had ? [1, 1] : undefined }, async () => {
        const result = await modsApi.acceptOffer(offer)
        const withMods = await onInstalled()
        if (result.kept) say(stays(result, offer), true)
        else if (result.enabled) say(`${result.name} is ${had ? `updated to ${version}` : 'installed'}. ${withMods ? 'The next Play loads it.' : 'Play starts without mods; switch them on there to use it.'}`)
        else say(`${result.name} is installed but stays off. ${reasons(result, offer)}`, true)
      })
    },
    /** A shared list: `offer` is what it was said to do for `target`. */
    installSet: (target: InstallationView, text: string, offer: Offer) => one({ id: offer.id, name: offer.name }, async () => {
      const result = await modsApi.acceptSet(target.installationId, text, offer)
      await onInstalled()
      const where = `for ${target.name}`
      if (result.enabled) say(`Installed ${result.name} ${where}.`)
      else say(`Installed ${result.name} ${where}, but not all of them are on. ${reasons(result, offer)}`, true)
    }),
    /** One after the other. One that fails does not keep the others from theirs. */
    updateAll: async (updates: Update[]) => {
      const done: string[] = []
      const problems: string[] = []
      cancelled.current = false
      for (const [index, { offer: { id, name, installation } }] of updates.entries()) {
        if (cancelled.current) break
        setInstalling({ id, name, update: [index + 1, updates.length] })
        try {
          // What came before may have changed what this one does, or done it.
          const update = (await modsApi.updates(installation)).find(update => update.offer.id === id)
          if (update && !update.plain) problems.push(`${name} needs a look first.`)
          if (update?.plain) {
            const result = await modsApi.acceptOffer(update.offer)
            if (result.kept) problems.push(stays(result, update.offer))
            else done.push(name)
          } else if (!update) done.push(name)
        } catch (error) {
          if (!cancelled.current) problems.push(`${name}: ${error}`)
        }
      }
      try {
        await onInstalled()
      } catch (error) {
        problems.push(String(error))
      }
      const rest = updates.length - done.length - problems.length
      say([
        done.length ? `Updated ${listing(done)}.` : '',
        cancelled.current && rest > 0 ? `Cancelled. ${done.length ? 'The others are' : 'Your mods are'} as before.` : '',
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
    <Large key={shown} mod={mod} index={shown} lost={lost} alt={`${mod.name}, picture ${there.indexOf(shown) + 1} of ${there.length}`} />
    {there.length > 1 && <div className="thumbs" role="group" aria-label="Pictures">
      {there.map((index, at) => <Thumb key={index} mod={mod} index={index} label={`Picture ${at + 1}`} shown={index === shown} show={() => setChosen(index)} />)}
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

const count = (amount: number) => amount.toLocaleString(undefined, { notation: 'compact', maximumFractionDigits: 1 })
/** The list writes days as 2026-12-22. */
const day = (date: string) => {
  const at = new Date(`${date.slice(0, 10)}T12:00`)
  return Number.isNaN(at.getTime()) ? date : at.toLocaleDateString(undefined, { dateStyle: 'medium' })
}

function Mark({ presence }: { presence: Presence }) {
  switch (presence) {
    case 'on': return <State tone="good">Installed</State>
    case 'off': return <span>Installed, off</span>
    case 'held': return <span>Installed, older</span>
    case 'older': return <span className="newer"><ArrowUpCircle aria-hidden />Update</span>
    case 'own': return <span>Your own copy</span>
    case 'none': return null
  }
}

export function SearchField({ filter, change }: { filter: Filter; change: (filter: Filter) => void }) {
  return <label className="search"><Search aria-hidden />
    <input type="search" className="text-input" aria-label="Search mods" placeholder="Search mods" value={filter.text}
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

  if (!list) return problem ? <Notice error>{problem}</Notice> : <Empty title="Reading the list of mods…" />
  if (list.unavailable) return <Empty title="No mods to browse for this runtime">{list.unavailable}</Empty>
  if (!list.generated) return looking
    ? <p className="state" role="status"><LoaderCircle className="spin" aria-hidden /> Getting the list of mods…</p>
    : <div className="question"><strong>The list of mods could not be read</strong>
      <p>{problem || 'Mods from a file or a folder can be installed without it.'}</p>
      <div className="actions"><Button onClick={again}>Try again</Button></div>
    </div>

  // Not every list counts them.
  const counted = list.mods.some(mod => mod.downloads > 0)
  const sort = !counted && filter.sort === 'popular' ? 'name' : filter.sort
  const shown = narrow(list.mods, { ...filter, sort })
  const narrowed = Boolean(filter.text.trim() || filter.kind)
  return <div ref={root} className="browse">
    <div className="filter">
      <div className="kinds" role="group" aria-label="Kind">
        {['', ...kindsOf(list.mods)].map(kind => <button key={kind} type="button" aria-pressed={filter.kind === kind}
          onClick={() => change({ ...filter, kind })}>{kind ? kindName(kind) : 'All'}</button>)}
      </div>
      <Select<Filter['sort']> label="Sort by" value={sort} onChange={sort => change({ ...filter, sort })} options={[
        ...counted ? [{ value: 'popular' as const, label: 'Most downloaded' }] : [],
        { value: 'new', label: 'Newest' },
        { value: 'name', label: 'Name' },
      ]} />
    </div>
    {problem && <Notice>There may be newer mods: {problem} <button type="button" className="link" onClick={again}>Try again</button></Notice>}
    <p className="sr-only" role="status">{shown.length} mod{shown.length === 1 ? '' : 's'}</p>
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
            {installing === mod.id ? <span>Installing…</span>
              : presence(mod) !== 'none' ? <Mark presence={presence(mod)} />
                : mod.downloads > 0 && <span title={`${mod.downloads.toLocaleString()} downloads`}><Download aria-hidden /><span className="sr-only">Downloads: </span>{count(mod.downloads)}</span>}
          </span>
        </button>
      </li>)}
    </ul> : <div className="empty"><strong>{narrowed ? 'No mod matches' : 'No mods for this runtime yet'}</strong>
      <p>{narrowed ? 'Only mods that work with your runtime are listed.' : 'None of the listed mods works with it.'}</p>
      {narrowed && <Button variant="secondary" onClick={() => change({ ...filter, text: '', kind: '' })}>Show all mods</Button>}
    </div>}
    <p className="text source">{list.list === 'native'
      ? <>From the list of <WebLink href="https://git.gtahub.st/pengvin-community/pengvin-community-mods">PengVIn's community</WebLink> of {day(list.generated)}. It collects these mods and does not vouch for them. Each page links the code, so that you can verify a mod before you install it.</>
      : <>From <WebLink href="https://github.com/CrumbleCode/aVIary-registry">aVIary's list</WebLink> of {day(list.generated)}, which its curators review and sign. Only mods that work with your runtime are shown.</>}</p>
  </div>
}

// ───────── One mod ─────────

const stepText = ({ name, version, author, download, built, digest, replaces }: OfferStep) => {
  const what = `${name}${version ? ` ${version}` : ''}`
  if (replaces) return `${replaces.listed ? 'Updates' : 'Replaces your own copy of'} ${name}${replaces.version ? ` ${replaces.version}` : ''}${version ? ` with ${version}` : ''}`
  return digest ? `Also turns on ${what}` : `Also installs ${what} by ${author}${download ? `, ${formatBytes(download)}` : built ? ', built here too' : ''}`
}

/** What an install does. `along`: the steps nobody asked for by name. */
export function OfferEffects({ offer: { steps, download, turnsOff, sharedHotkeys }, along }: { offer: Offer; along: OfferStep[] }) {
  return <ul className="what" aria-label="What this does">
    {download > 0 && <li>Downloads {formatBytes(download)}{steps.filter(step => step.download).length > 1 ? ' in all' : ''}</li>}
    {steps.some(step => step.built) && <li>{steps.length === 1 ? 'Builds it' : steps.every(step => step.built) ? 'Builds them' : `Builds ${listing(steps.filter(step => step.built).map(step => step.name))}`} from source on this computer, in a container without your files. That can take some minutes</li>}
    {steps.map(step => step.replaces && !along.includes(step) && <li key={step.id}>{stepText(step)}</li>)}
    {steps.map(({ id, name, homepage, replaces }) => replaces?.movedFrom &&
      <li key={id} className="warn">{name} now comes from {address(homepage)}, no longer from {address(replaces.movedFrom)}</li>)}
    {along.map(step => <li key={step.id}>{stepText(step)}</li>)}
    {turnsOff.map(other => <li key={other.id} className="warn">Turns off {other.name}, which does not work with {steps.length - along.length === 1 ? 'it' : 'them'}</li>)}
    {sharedHotkeys.map(({ key, with: other }) => <li key={`${key}/${other}`} className="warn">{key} is used by {other} too</li>)}
  </ul>
}

/** What a mod can do and who has looked at it. `author`: of the one mod it is
 * about. `code`: where the user can look at it. */
export function Trust({ list, powers, author, code, say }: { list: ListName; powers: string; author?: string; code?: string | null; say?: (text: string) => void }) {
  const what = `A mod is a program of its own. On this runtime it ${powers}.`
  const it = author ? 'it' : 'them'
  return list === 'native'
    ? <p>{what} Nobody vouches for the mods in this list, and Pierhead does not check them. Verify {it} yourself{code && <>, for example by reading <WebLink href={code} onError={say}>exactly this code</WebLink></>}, and install {it} only if you trust {author ?? 'their authors'}.</p>
    : <p>{what} aVIary's curators review the list; Pierhead does not check the code. Install {it} only if you trust {author ?? 'their authors'}.</p>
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
  const verb = presence === 'older' || presence === 'held' ? `Update to ${main?.version ?? 'the newest version'}` : main?.digest ? 'Turn on' : 'Install'
  const versions = mod?.versions ?? []
  // Everything since the installed version is new; without one, the newest.
  const since = Math.max(1, versions.findIndex(version => version.version === installed?.version))
  const fresh = versions.slice(0, since).filter(version => version.changelog)
  const older = versions.slice(since).filter(version => version.changelog)
  const keeping = installed && presence !== 'own' && installing?.id !== id && <div className="keep">
    <Toggle checked={installed.locked} disabled={Boolean(locked) || installing !== null} onChange={event => hold(event.target.checked)}>Stay on {installed.version ?? 'this version'}</Toggle>
    {installed.previous && <Button size="sm" variant="secondary" disabled={Boolean(locked) || installing !== null} onClick={goBack}><Undo2 /> Go back to {installed.previous.version ?? 'the version before'}</Button>}
  </div>
  return <Page title={name} back={back} layout="wide">
    {problem && <Notice error>{problem}</Notice>}
    {!mod && !problem && <Empty title="Reading what is known about it…" />}
    {mod && <div ref={top} tabIndex={-1} className="mod-page" aria-label={mod.name} role="group">
      <aside className="mod-side">
        <div className="mod-install" role="group" aria-label="Install">
        {installing?.id === id ? <InstallState progress={progress} onCancel={installs.cancel} />
          : presence === 'on' ? <>
            <State tone="good">Installed. {installed?.version ? `Version ${installed.version}` : ''}</State>
            <Button variant="secondary" onClick={manage}>Show installed mods</Button>
          </> : <>
            <Button className="btn-large" disabled={!offer || byHand(offer.missing) || Boolean(locked) || installing !== null} onClick={() => { if (offer) void installs.install(offer) }}><Download /> {verb}</Button>
            {locked ? <p>{locked}</p> : installing ? <p>{installing.name} is being installed.</p> : null}
            {refused && <Notice>{refused}</Notice>}
            {offer && <>
              <OfferEffects offer={offer} along={along} />
              <NeedsNote missing={offer.missing} along />
              {byHand(offer.missing) && <Button variant="secondary" onClick={() => setRound(round => round + 1)}>Look again</Button>}
              <Trust list={mod.list} powers={powers} author={mod.author} code={mod.code} say={say} />
            </>}
          </>}
        {keeping}
        </div>
        <dl className="facts">
          <dt>By</dt><dd>{mod.author}</dd>
          <dt>Version</dt><dd>{mod.version}{mod.released && `, ${day(mod.released)}`}</dd>
          <dt>Kind</dt><dd>{mod.categories.map(kindName).join(', ')}{mod.kind === 'framework' ? ', used by other mods' : ''}</dd>
          {mod.hotkeys.length > 0 && <><dt>Keys</dt><dd className="chords">{mod.hotkeys.map(key => <span key={key}><Keyed text={key} about /></span>)}</dd></>}
          {installed && mod.list === 'native' && <><dt>Settings</dt><dd>If it has any, in the game: Pause, Settings, PengVIn, Mods</dd></>}
          {settings && <><dt>{mod.list === 'native' ? 'Files' : 'Settings'}</dt><dd>{mod.list === 'native' && 'In '}{settings}</dd></>}
          {mod.requires.length > 0 && <><dt>Needs</dt><dd>{mod.requires.map(need => need.name).join(', ')}</dd></>}
          {mod.conflicts.length > 0 && <><dt>Not with</dt><dd>{mod.conflicts.join(', ')}</dd></>}
          {mod.downloads > 0 && <><dt>Downloads</dt><dd>{mod.downloads.toLocaleString()}</dd></>}
          {mod.license && <><dt>Licence</dt><dd>{mod.license}</dd></>}
          <dt>Page</dt><dd><WebLink href={mod.homepage} onError={say}>{address(mod.homepage)}</WebLink></dd>
          {mod.code && <><dt>Code</dt><dd><WebLink href={mod.code} onError={say}>Of this version</WebLink></dd></>}
          {mod.upstream && <><dt>Made from</dt><dd><WebLink href={mod.upstream} onError={say}>{address(mod.upstream)}</WebLink></dd></>}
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
        {mod.controls && <Section title="Controls"><KeyList text={mod.controls} /></Section>}
        {mod.howToUse && (mod.list === 'native' ? <Section title="Good to know"><Remarks text={mod.howToUse} /></Section>
          : <Section title="How to use it"><Prose text={mod.howToUse} /></Section>)}
        {fresh.map(version => <Section key={version.version} title={`What is new in ${version.version}`} aside={fresh.length > 1 && <p>{day(version.released)}</p>}>
          <Markdown text={version.changelog} />
        </Section>)}
        {older.length > 0 && <More summary="Earlier versions">
          {older.map(version => <Section key={version.version} title={version.version} aside={<p>{day(version.released)}</p>}>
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
  return noted.length > 0 && <More summary="What is new">
    {noted.map(({ id, name, version, released, changelog }: VersionNotes & { id: string; name: string }) =>
      <Section key={`${id}/${version}`} title={`${name} ${version}`} aside={<p>{day(released)}</p>}><Markdown text={changelog} /></Section>)}
  </More>
}
