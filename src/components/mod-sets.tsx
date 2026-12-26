// A mod set is the mods that are on, as one line of text: to share with
// somebody else, or to take to another runtime. Both end in AddSet, which says
// what becomes of every mod before anything is installed.
import { Copy, Download } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Button } from './ui/button'
import { OfferEffects, Trust, type ModInstalls } from './mod-browser'
import { byHand, NeedsNote } from './needs'
import { formatBytes, Notice, Row, Select, State } from './shared'
import { isNative, modsApi, powers, type InstallationView, type SetMod, type SetOffer } from '@/lib/mods'

/** Brings a panel that just opened into view. */
function usePanel() {
  const panel = useRef<HTMLElement>(null)
  useEffect(() => { panel.current?.scrollIntoView?.({ block: 'start', behavior: 'smooth' }) }, [])
  return panel
}

export function ShareSet({ line, own, close }: {
  line: string
  /** Names of the mods that others have to get as a file. */
  own: string[]
  close: () => void
}) {
  const panel = usePanel()
  const text = useRef<HTMLTextAreaElement>(null)
  const [copied, setCopied] = useState<boolean | null>(null)
  const copy = () => {
    text.current?.select()
    if (!navigator.clipboard) return setCopied(false)
    void navigator.clipboard.writeText(line).then(() => setCopied(true)).catch(() => setCopied(false))
  }
  return <section ref={panel} className="section question" aria-label="Share your mods">
    <h2>Share your mods</h2>
    <p>Send this line to somebody. They choose <strong>Add a list…</strong> under their own mods and get the same ones. It holds their names and versions, and nothing about you.</p>
    <textarea ref={text} className="text-input mono" aria-label="Your list of mods" readOnly rows={3} value={line} onFocus={event => event.target.select()} />
    {own.length > 0 && <p>{own.join(' and ')} {own.length === 1 ? 'is' : 'are'} from your own files, so others need the file from you.</p>}
    {copied === false && <Notice>It could not be copied. The line is selected; press Ctrl+C.</Notice>}
    <div className="actions">
      <Button onClick={copy}><Copy /> {copied ? 'Copied' : 'Copy'}</Button>
      <Button variant="quiet" onClick={close}>Close</Button>
    </div>
  </section>
}

export function AddSet({ given, targets, disabled, installs, close }: {
  /** The line of the user's own mods, or null to ask for one. */
  given: string | null
  /** Where they can go. */
  targets: InstallationView[]
  disabled: boolean
  installs: ModInstalls
  close: () => void
}) {
  const panel = usePanel()
  const [to, setTo] = useState(targets[0].installationId)
  const [text, setText] = useState(given ?? '')
  const [set, setSet] = useState<SetOffer | null>(null)
  const [problem, setProblem] = useState('')
  /** Asked for once for each; the stored list does when there is no newer one. */
  const lists = useRef(new Map<string, Promise<unknown>>())
  /** Goes up to look again at what is missing. */
  const [round, setRound] = useState(0)
  const target = targets.find(item => item.installationId === to) ?? targets[0]
  const wanted = text.trim()
  useEffect(() => {
    let current = true
    setSet(null)
    setProblem('')
    if (!wanted) return
    const list = lists.current.get(to) ?? modsApi.refreshCatalogue(to).catch(() => undefined)
    lists.current.set(to, list)
    list.then(() => modsApi.set(to, wanted))
      .then(set => { if (current) setSet(set) }).catch(error => { if (current) setProblem(String(error)) })
    return () => { current = false }
  }, [to, wanted, round])

  const offer = set?.offer
  const step = (id: string) => offer?.steps.find(step => step.id === id)
  const fate = (mod: SetMod) => {
    switch (mod.fate) {
      case 'on': return mod.has ? `You have version ${mod.has}` : 'You have it'
      case 'own': return 'From your own files. It stays off until you allow its code there.'
      case 'missing': return mod.reason
      case 'install': {
        const { author, download, digest } = step(mod.id) ?? {}
        const other = mod.version && mod.version !== mod.gets ? `, the list was made with ${mod.version}` : ''
        return `Version ${mod.gets}${author ? ` by ${author}` : ''}${download ? `, ${formatBytes(download)}` : digest ? ', already on this computer' : ''}${other}`
      }
    }
  }
  const coming = set?.mods.filter(mod => mod.fate === 'install' || mod.fate === 'own').length ?? 0
  const listed = set?.mods.some(mod => mod.fate === 'install')
  return <section ref={panel} className="section question" aria-label={given ? 'Use these mods on another runtime' : 'Add a list of mods'}>
    <h2>{given ? 'Use these mods on another runtime' : 'Add a list of mods'}</h2>
    {!given && <label className="field"><span>The line somebody shared with you</span>
      <textarea className="text-input mono" rows={3} autoFocus spellCheck={false} placeholder="vi-mods/1 …" value={text} onChange={event => setText(event.target.value)} />
    </label>}
    {targets.length > 1 && <Row title="Runtime" description="Saves and settings of the mods stay where they are.">
      <Select aria-label="Runtime for these mods" value={to} onChange={event => setTo(event.target.value)}>
        {targets.map(item => <option key={item.installationId} value={item.installationId}>{item.name} {item.version}</option>)}
      </Select>
    </Row>}
    {problem && <Notice error>{problem}</Notice>}
    {wanted && !set && !problem && <p role="status">Looking for these mods…</p>}
    {set && <>
      <div className="rows" role="group" aria-label="Mods in this list">
        {set.mods.map(mod => <Row key={mod.id} title={mod.name} description={fate(mod)}>
          {mod.fate === 'on' ? <State tone="good">On</State> : mod.fate === 'missing' ? <State tone="warn">Left out</State> : null}
        </Row>)}
      </div>
      {offer ? <>
        <OfferEffects offer={offer} along={offer.steps.filter(step => !set.mods.some(mod => mod.id === step.id))} />
        <NeedsNote missing={offer.missing} along />
        <p>They are added to {set.profile}, the mod profile Play uses for {target.name}.</p>
        {listed && <Trust list={isNative(target.availability) ? 'native' : 'windows'} powers={powers(target.availability)} />}
      </> : <p>There is nothing to install for {target.name}.</p>}
    </>}
    <div className="actions">
      {offer && byHand(offer.missing) ? <Button onClick={() => setRound(round => round + 1)}>Look again</Button> : offer && <Button disabled={disabled || installs.installing !== null} onClick={() => { close(); void installs.installSet(target, wanted, offer) }}>
        <Download /> {coming === 1 ? 'Install it' : `Install ${coming} mods`}</Button>}
      <Button variant="quiet" onClick={close}>{set && !offer ? 'Close' : 'Cancel'}</Button>
    </div>
  </section>
}
