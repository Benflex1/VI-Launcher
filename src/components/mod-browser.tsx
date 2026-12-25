import { ArrowUpCircle, Download, LoaderCircle, Search } from 'lucide-react'
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject, type ReactNode } from 'react'
import { api } from '@/lib/api'
import {
  issueText, kindName, kindsOf, lines, modsApi, narrow, type CatalogueCard, type CataloguePage, type CatalogueView, type Filter, type Offer, type OfferStep, type Presence,
} from '@/lib/mods'
import { Button } from './ui/button'
import { InstallState, useInstallProgress } from './needs'
import { Empty, formatBytes, Notice, Page, Section, Select, State, WebLink } from './shared'

// ───────── The one install that can run ─────────

export type ModInstalls = ReturnType<typeof useModInstalls>

/** The app holds it, so an install goes on while other pages are open. */
export function useModInstalls({ say, onInstalled }: {
  /** Tells the user how it ended, wherever they are. */
  say: (text: string, error?: boolean) => void
  /** The profile changed. Resolves to whether Play starts with mods. */
  onInstalled: () => Promise<boolean>
}) {
  const [installing, setInstalling] = useState<{ id: string; name: string } | null>(null)
  /** Goes up when an install ended, so that a page reads its lists again. */
  const [ended, setEnded] = useState(0)
  const progress = useInstallProgress(installing !== null)
  return {
    installing, progress, ended,
    install: async (offer: Offer) => {
      setInstalling({ id: offer.id, name: offer.name })
      try {
        const { name, enabled, issues } = await modsApi.acceptOffer(offer)
        const withMods = await onInstalled()
        if (enabled) say(`${name} is installed. ${withMods ? 'The next Play loads it.' : 'Play starts without mods; switch them on there to use it.'}`)
        else say(`${name} is installed but stays off. ${issues.map(issue => issueText(issue, id => id === offer.id ? offer.name : offer.steps.find(step => step.id === id)?.name ?? id)).join(' ')}`, true)
      } catch (error) {
        say(String(error), true)
      } finally {
        setInstalling(null)
        setEnded(count => count + 1)
      }
    },
    cancel: () => void api.cancelRuntimeInstall().catch(error => say(String(error), true)),
  }
}

// ───────── The list ─────────

export type ModList = ReturnType<typeof useModList>

/**
 * The listed mods for an installation. The stored list is there at once; a
 * newer one is only looked for while the user browses.
 */
export function useModList(installation: string | null | undefined, browsing: boolean) {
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
      setLooking(browsing)
      try {
        const { unavailable } = await read()
        // Nothing is fetched for a runtime that has no list.
        if (browsing && !unavailable && await modsApi.refreshCatalogue()) await read()
      } catch (error) {
        if (current) setProblem(String(error))
      } finally {
        if (current) setLooking(false)
      }
    }
    void look()
    return () => { current = false }
  }, [installation, browsing, round])
  return { list, looking, problem, again: useCallback(() => setRound(round => round + 1), []) }
}

// ───────── Pictures ─────────

const stills = new Set(['gameplay', 'vehicles', 'characters', 'camera', 'music', 'menus', 'tools', 'coop'])
const alike: Record<string, string> = { trainers: 'menus', multiplayer: 'coop' }
/** A still life for a mod without a picture of its own. */
export const still = (kinds: string[]) =>
  `/kinds/${kinds.map(kind => alike[kind] ?? kind).find(kind => stills.has(kind)) ?? 'gameplay'}.webp`

/** What was fetched since the launcher started. A failure may be tried again. */
const fetched = new Map<string, Promise<string>>()
function fetchPicture(id: string, index: number, size: 'small' | 'large') {
  const key = `${id}/${index}/${size}`
  const known = fetched.get(key)
  if (known) return known
  const picture = modsApi.picture(id, index, size)
  fetched.set(key, picture)
  picture.catch(() => fetched.delete(key))
  return picture
}

/** The address of a picture as soon as the element comes near the window. */
function usePicture(at: RefObject<Element | null>, mod: Pick<CatalogueCard, 'id' | 'pictures' | 'categories'>, index: number, size: 'small' | 'large') {
  const { id, pictures } = mod
  const [address, setAddress] = useState<string | null>(null)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    if (!pictures || !at.current) return
    let current = true
    const fetch = () => {
      fetchPicture(id, index, size).then(address => { if (current) { setAddress(address); setFailed(false) } }).catch(() => { if (current) setFailed(true) })
    }
    if (typeof IntersectionObserver === 'undefined') fetch()
    const watch = typeof IntersectionObserver === 'undefined' ? null : new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return
      watch?.disconnect()
      fetch()
    }, { rootMargin: '400px' })
    watch?.observe(at.current)
    return () => { current = false; watch?.disconnect() }
  }, [at, id, pictures, index, size])
  return address ?? (!pictures || failed ? still(mod.categories) : null)
}

/** The first picture of a mod, or the still life of its kind. */
export function ModPicture({ mod }: { mod: Pick<CatalogueCard, 'id' | 'pictures' | 'categories'> }) {
  const at = useRef<HTMLSpanElement>(null)
  const address = usePicture(at, mod, 0, 'small')
  return <span ref={at} className="picture" aria-hidden><Shot address={address} /></span>
}

/** It fills its frame, unless too much of it would be cut off, as with a banner. */
function Shot({ address, alt = '' }: { address: string | null; alt?: string }) {
  const [whole, setWhole] = useState(false)
  return address && <img src={address} alt={alt} data-whole={whole || undefined} onLoad={({ currentTarget: { naturalWidth, naturalHeight } }) => {
    const shape = naturalWidth / naturalHeight
    setWhole(shape > 2.3 || shape < 1.2)
  }} />
}

function Gallery({ mod }: { mod: CataloguePage }) {
  const [index, setIndex] = useState(0)
  const at = useRef<HTMLDivElement>(null)
  const address = usePicture(at, mod, index, 'large')
  return <div className="gallery">
    <div ref={at} className="picture picture-large"><Shot address={address} alt={mod.pictures ? `${mod.name}, picture ${index + 1} of ${mod.pictures}` : ''} /></div>
    {mod.pictures > 1 && <div className="thumbs" role="group" aria-label="Pictures">
      {Array.from({ length: mod.pictures }, (_, other) => <Thumb key={other} mod={mod} index={other} shown={other === index} show={() => setIndex(other)} />)}
    </div>}
  </div>
}

function Thumb({ mod, index, shown, show }: { mod: CataloguePage; index: number; shown: boolean; show: () => void }) {
  const at = useRef<HTMLButtonElement>(null)
  const address = usePicture(at, mod, index, 'small')
  return <button ref={at} type="button" className="picture" aria-label={`Picture ${index + 1}`} aria-pressed={shown} onClick={show}><Shot address={address} /></button>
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

  const shown = narrow(list.mods, filter)
  const narrowed = Boolean(filter.text.trim() || filter.kind)
  return <div ref={root} className="browse">
    <div className="filter">
      <div className="kinds" role="group" aria-label="Kind">
        {['', ...kindsOf(list.mods)].map(kind => <button key={kind} type="button" aria-pressed={filter.kind === kind}
          onClick={() => change({ ...filter, kind })}>{kind ? kindName(kind) : 'All'}</button>)}
      </div>
      <Select aria-label="Sort by" value={filter.sort} onChange={event => change({ ...filter, sort: event.target.value as Filter['sort'] })}>
        <option value="popular">Most downloaded</option>
        <option value="new">Newest</option>
        <option value="name">Name</option>
      </Select>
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
    <p className="text source">From <WebLink href="https://github.com/CrumbleCode/aVIary-registry">aVIary's list</WebLink> of {day(list.generated)}, which its curators review and sign. Only mods that work with your runtime are shown.</p>
  </div>
}

// ───────── One mod ─────────

const stepText = ({ name, version, author, download, replaces }: OfferStep) => {
  const what = `${name}${version ? ` ${version}` : ''}`
  if (replaces) return `${replaces.listed ? 'Updates' : 'Replaces your own copy of'} ${name}${replaces.version ? ` ${replaces.version}` : ''}${version ? ` with ${version}` : ''}`
  return download ? `Also installs ${what} by ${author}, ${formatBytes(download)}` : `Also turns on ${what}`
}

/** Everything about a mod, and what installing it does before it is done. */
export function ModDetails({ id, card, installation, powers, presence, installs, locked, back, manage, settings, say }: {
  id: string
  card: CatalogueCard | undefined
  installation: string | null
  /** What its code may do there. */
  powers: string
  presence: Presence
  installs: ModInstalls
  /** Why nothing can be installed now, or false. */
  locked: string | false
  back: { label: string; open: () => void }
  /** Shows the installed mods. */
  manage: () => void
  /** Links to its settings files, when it has some. */
  settings: ReactNode
  say: (text: string) => void
}) {
  const [mod, setMod] = useState<CataloguePage | null>(null)
  const [offer, setOffer] = useState<Offer | null>(null)
  const [refused, setRefused] = useState('')
  const [problem, setProblem] = useState('')
  const top = useRef<HTMLDivElement>(null)
  const { installing, progress, ended } = installs
  useEffect(() => { top.current?.focus({ preventScroll: true }) }, [])
  useEffect(() => {
    let current = true
    modsApi.catalogueEntry(id).then(mod => { if (current) setMod(mod) }).catch(error => { if (current) setProblem(String(error)) })
    return () => { current = false }
  }, [id])
  useEffect(() => {
    if (!installation || presence === 'on') return
    let current = true
    setRefused('')
    modsApi.offer(installation, id).then(offer => { if (current) setOffer(offer) }).catch(error => { if (current) { setOffer(null); setRefused(String(error)) } })
    return () => { current = false }
  }, [installation, id, presence, ended])

  const name = mod?.name ?? card?.name ?? id
  const main = offer?.steps.find(step => step.id === id)
  const along = offer?.steps.filter(step => step.id !== id) ?? []
  const verb = presence === 'older' ? `Update to ${main?.version ?? 'the newest version'}` : main && !main.download ? 'Turn on' : 'Install'
  const [newest, ...older] = mod?.versions ?? []
  return <Page title={name} back={back} layout="wide">
    {problem && <Notice error>{problem}</Notice>}
    {!mod && !problem && <Empty title="Reading what is known about it…" />}
    {mod && <div ref={top} tabIndex={-1} className="mod-page" aria-label={mod.name} role="group">
      <aside className="mod-side">
        <div className="mod-install" role="group" aria-label="Install">
        {installing?.id === id ? <InstallState progress={progress} onCancel={installs.cancel} />
          : presence === 'on' ? <>
            <State tone="good">Installed. {card && card.version ? `Version ${card.version}` : ''}</State>
            <Button variant="secondary" onClick={manage}>Show installed mods</Button>
          </> : <>
            <Button className="btn-large" disabled={!offer || Boolean(locked) || installing !== null} onClick={() => { if (offer) void installs.install(offer) }}><Download /> {verb}</Button>
            {locked ? <p>{locked}</p> : installing ? <p>{installing.name} is being installed.</p> : null}
            {refused && <Notice>{refused}</Notice>}
            {offer && <>
              <ul className="what" aria-label="What this does">
                {offer.download > 0 && <li>Downloads {formatBytes(offer.download)}{along.some(step => step.download) ? ' in all' : ''}</li>}
                {main?.replaces && <li>{stepText(main)}</li>}
                {along.map(step => <li key={step.id}>{stepText(step)}</li>)}
                {offer.turnsOff.map(other => <li key={other.id} className="warn">Turns off {other.name}, which does not work with it</li>)}
                {offer.sharedHotkeys.map(({ key, with: other }) => <li key={`${key}/${other}`} className="warn">{key} is used by {other} too</li>)}
              </ul>
              <p>A mod is a program of its own. On this runtime it {powers}. aVIary's curators review the list; VI Launcher does not check the code. Install it only if you trust {mod.author}.</p>
            </>}
          </>}
        </div>
        <dl className="facts">
          <dt>By</dt><dd>{mod.author}</dd>
          <dt>Version</dt><dd>{mod.version}, {day(mod.released)}</dd>
          <dt>Kind</dt><dd>{mod.categories.map(kindName).join(', ')}{mod.kind === 'framework' ? ', used by other mods' : ''}</dd>
          {mod.hotkeys.length > 0 && <><dt>Keys</dt><dd>{mod.hotkeys.join(', ')}</dd></>}
          {settings && <><dt>Settings</dt><dd>{settings}</dd></>}
          {mod.requires.length > 0 && <><dt>Needs</dt><dd>{mod.requires.map(need => need.name).join(', ')}</dd></>}
          {mod.conflicts.length > 0 && <><dt>Not with</dt><dd>{mod.conflicts.join(', ')}</dd></>}
          {mod.downloads > 0 && <><dt>Downloads</dt><dd>{mod.downloads.toLocaleString()}</dd></>}
          <dt>Licence</dt><dd>{mod.license}</dd>
          <dt>Page</dt><dd><WebLink href={mod.homepage} onError={say}>{mod.homepage.replace(/^https:\/\/(www\.)?/, '')}</WebLink></dd>
        </dl>
      </aside>
      <div className="mod-main">
        <Gallery key={mod.id} mod={mod} />
        <div className="mod-text">
        <p className="lead">{mod.summary}</p>
        {mod.description && <p className="text lined">{mod.description}</p>}
        {mod.howToUse && <Section title="How to use it"><p className="text lined">{mod.howToUse}</p></Section>}
        {newest?.changelog && <Section title={`What is new in ${newest.version}`}><Notes text={newest.changelog} /></Section>}
        {older.some(version => version.changelog) && <details className="more">
          <summary>Earlier versions</summary>
          {older.filter(version => version.changelog).map(version => <Section key={version.version} title={version.version} aside={<span>{day(version.released)}</span>}>
            <Notes text={version.changelog} />
          </Section>)}
        </details>}
        </div>
      </div>
    </div>}
  </Page>
}

function Notes({ text }: { text: string }) {
  return <div className="notes">
    {lines(text).map(({ kind, text }, index) => kind === 'heading' ? <h3 key={index}>{text}</h3> : <p key={index} className={kind === 'item' ? 'point' : undefined}>{text}</p>)}
  </div>
}
