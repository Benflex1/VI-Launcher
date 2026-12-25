import { useEffect, useRef, useState } from 'react'
import { FolderPlus, X } from 'lucide-react'
import { api, type Protons, type Setup } from '@/lib/api'
import { describeFolder } from '@/lib/folders'
import { pickPath } from '@/lib/picker'
import { Button } from './ui/button'
import { Notice, Page, Row, Section, Select, State, Toggle, type Run } from './shared'

/** Where Settings leads. */
export type SettingsTarget = 'Updates'

export function SettingsPage({ setup, pending, playing = false, atSystem = false, run, refresh, open }: {
  setup: Setup
  pending: boolean
  playing?: boolean
  /** The user came for the checks of this computer. */
  atSystem?: boolean
  run: Run
  refresh: () => Promise<void>
  open: (page: SettingsTarget) => void
}) {
  const [problem, setProblem] = useState('')
  const [protons, setProtons] = useState<Protons | null>(null)
  const system = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!setup.mock) void api.protons().then(setProtons).catch(() => undefined)
  }, [setup])
  useEffect(() => { if (atSystem) system.current?.scrollIntoView?.({ block: 'start' }) }, [atSystem, protons])
  const roots = setup.runtimeRoots
  const game = setup.gameDirectory

  const save = (action: () => Promise<unknown>, label?: string) => void run(async () => {
    await action()
    await refresh()
  }, label)
  /** Folder changes are saved at once, like every other setting. */
  const saveFolders = (nextRoots: string[], nextGame: string, label: string) =>
    save(() => api.saveHostSettings(nextRoots, nextGame || null), label)
  const later = playing ? 'Saved. Applies from the next session.' : undefined

  /** Picks a folder, checks it, and returns it only when it can be used. */
  const choose = async (kind: 'runtime' | 'game', current: string, title: string) => {
    setProblem('')
    const chosen = await pickPath({ kind: 'directory', current, title })
    if (!chosen) return null
    const check = await api.validateDirectory(chosen, kind)
    if (!check.valid) {
      setProblem(describeFolder(check, '').message)
      return null
    }
    return chosen
  }

  const changeGame = async () => {
    const chosen = await choose('game', game, 'Choose the folder with your game files')
    if (chosen) saveFolders(roots, chosen, 'Game folder changed')
  }
  const addRoot = async () => {
    const chosen = await choose('runtime', roots[0] ?? '', 'Add a folder that contains runtimes')
    if (chosen && !roots.includes(chosen)) saveFolders([...roots, chosen], game, 'Folder added')
  }

  return <Page title="Settings">
    <Section label="Launcher">
      <div className="rows"><Row title="Launcher updates" description="Look for a newer VI Launcher and read what changed.">
        <Button variant="secondary" onClick={() => open('Updates')}>Updates</Button>
      </Row></div>
    </Section>

    <Section title="Folders">
      {problem && <Notice error>{problem}</Notice>}
      <div className="rows">
        <Row title="Game folder" description={game || 'Not chosen yet'}>
          <Button variant="secondary" disabled={pending} onClick={() => void changeGame()}>Change…</Button>
        </Row>
        <Row title="Runtime folders" description={`Extra places to look for runtimes. The ones next to your game, installed or imported are always found.${roots.length ? '' : ' No extra runtime folders.'}`}>
          <Button variant="secondary" aria-label="Add runtime folder" disabled={pending} onClick={() => void addRoot()}><FolderPlus /> Add…</Button>
        </Row>
        {roots.length > 0 && <ul className="files" aria-label="Runtime folders">
          {roots.map(root => <li key={root}>
            <span className="mono">{root}</span>
            <Button size="sm" variant="quiet" aria-label={`Remove ${root}`} title="Stops looking here. No files are deleted." disabled={pending}
              onClick={() => saveFolders(roots.filter(item => item !== root), game, 'Folder removed')}><X /> Remove</Button>
          </li>)}
        </ul>}
      </div>
    </Section>

    {!setup.mock && <Section title="While you play">
      <div className="rows">
        <Switch label="Keep the screen awake" value={setup.keepAwake} disabled={pending || !setup.keepAwakeAvailable}
          description={setup.keepAwakeAvailable ? 'The screen neither locks nor turns off during a session.' : 'It needs kde-inhibit or systemd-inhibit, which is not installed.'}
          change={value => save(() => api.sessionOptions(value, setup.performanceProfile), later)} />
        <Switch label="Use the performance power profile" value={setup.performanceProfile} disabled={pending || !setup.performanceAvailable}
          description={setup.performanceAvailable ? 'The power profile you had comes back after the session.' : 'It needs power-profiles-daemon, which is not installed.'}
          change={value => save(() => api.sessionOptions(setup.keepAwake, value), later)} />
        {protons && protons.found.length > 0 && <Row title="Proton" description="For the Windows runtimes VI Launcher installed. Automatic lets each runtime take the one on this computer that suits it, or VI Launcher's own. Applies from the next session.">
          <Select aria-label="Proton" value={protons.chosen ?? ''} disabled={pending}
            onChange={event => {
              const path = event.target.value || null
              save(() => api.setProton(path), 'Proton changed')
            }}>
            <option value="">Automatic</option>
            {protons.found.map(proton => <option key={proton.path} value={proton.path} title={proton.path}>{proton.name}</option>)}
            {protons.chosen && !protons.found.some(proton => proton.path === protons.chosen) &&
              <option value={protons.chosen}>{protons.chosen} (missing, Automatic is used)</option>}
          </Select>
        </Row>}
      </div>
    </Section>}

    <div ref={system}><Section title="This computer">
      {setup.mock ? <p className="text">Test mode does not look at this computer.</p> : <>
        <div className="rows" role="group" aria-label="Host capabilities">
          <Row title="Graphics card" description={setup.gpuName ?? 'It reports no memory use, so Diagnostics cannot show it.'} />
          {setup.health.map(cap => <Row key={cap.id} title={cap.label}
            description={cap.available ? cap.detail : `${cap.detail}${cap.hint ? `. ${cap.hint}` : ''}`}>
            <State tone={cap.available ? 'good' : 'warn'}>{cap.available ? 'Available' : 'Missing'}</State>
          </Row>)}
        </div>
        <p className="text">Something that is missing here never blocks Play, unless the runtime you use needs it. Play says so then.</p>
      </>}
    </Section></div>

    <Section label="Advanced"><details className="more">
      <summary>Advanced</summary>
      <div className="rows"><Switch label="Launcher memory watchdog" value={setup.watchdogEnabled} disabled={pending}
        description="Watches the available memory with runtimes that support it, and asks the game to stop when it stays critical. Turn it off to leave that to the runtime. Applies from the next session."
        change={value => save(() => api.setWatchdog(value), value ? 'Watchdog enabled' : 'Watchdog disabled')} /></div>
      <p className="text">To require a systemd scope or Bubblewrap for every launch, set "execution" in host.json.</p>
    </details></Section>
  </Page>
}

function Switch({ label, description, value, disabled, change }: {
  label: string; description: string; value: boolean; disabled: boolean; change: (value: boolean) => void
}) {
  return <Row title={label} description={description}>
    <Toggle aria-label={label} checked={value} disabled={disabled} onChange={event => change(event.target.checked)}>{value ? 'On' : 'Off'}</Toggle>
  </Row>
}
