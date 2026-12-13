import { useState } from 'react'
import { Boxes, ChevronDown, Download, FolderOpen, FolderPlus, HardDrive, ShieldCheck, X } from 'lucide-react'
import { api, type Setup } from '@/lib/api'
import { describeFolder } from '@/lib/folders'
import { pickPath } from '@/lib/picker'
import { Button } from './ui/button'
import { Empty, Header, Notice, Row, type Run } from './shared'

/** Where Settings leads: the pages that used to be top-level. */
export type SettingsTarget = 'Runtimes' | 'Updates'

export function SettingsPage({ setup, pending, run, refresh, open }: {
  setup: Setup
  pending: boolean
  run: Run
  refresh: () => Promise<void>
  open: (page: SettingsTarget) => void
}) {
  const [problem, setProblem] = useState('')
  const roots = setup.runtimeRoots
  const game = setup.gameDirectory

  /** Folder changes are saved at once, like every other setting. */
  const saveFolders = (nextRoots: string[], nextGame: string, label: string) => run(async () => {
    await api.saveHostSettings(nextRoots, nextGame || null)
    await refresh()
  }, label)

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
    if (chosen) await saveFolders(roots, chosen, 'Game folder changed')
  }
  const addRoot = async () => {
    const chosen = await choose('runtime', roots[0] ?? '', 'Add a folder that contains runtimes')
    if (chosen && !roots.includes(chosen)) await saveFolders([...roots, chosen], game, 'Folder added')
  }
  const removeRoot = (root: string) => saveFolders(roots.filter(item => item !== root), game, 'Folder removed')

  const missingOptional = setup.health.filter(cap => !cap.available)
  const selected = setup.runtimes.find(runtime => runtime.id === setup.prefs.selected)

  return <>
    <Header title="Settings" description="Runtimes, folders and launcher updates" />

    <section className="panel padded" aria-label="Launcher">
      <div className="setting-list">
        <Row title="Runtimes" description={`${setup.runtimes.length} runtime${setup.runtimes.length === 1 ? '' : 's'}${selected ? ` · ${selected.name} selected` : ''}`}>
          <Button size="sm" variant="outline" onClick={() => open('Runtimes')}><Boxes /> Manage runtimes</Button>
        </Row>
        <Row title="Launcher updates" description="Check for a newer VI Launcher and read what changed.">
          <Button size="sm" variant="outline" onClick={() => open('Updates')}><Download /> Updates</Button>
        </Row>
      </div>
    </section>

    <section className="panel padded" aria-label="Folders">
      <div className="section-title"><h2><FolderOpen size={18} /> Folders</h2></div>
      {problem && <Notice error>{problem}</Notice>}
      <div className="setting-list">
        <Row title="Game" description={game || 'Not chosen yet'}>
          <Button size="sm" variant="outline" disabled={pending} onClick={() => void changeGame()}><HardDrive size={14} /> Change…</Button>
        </Row>
        {roots.map(root => <Row key={root} title="Runtimes" description={root}>
          <Button size="sm" variant="ghost" aria-label={`Remove ${root}`} disabled={pending}
            onClick={() => void removeRoot(root)}><X size={14} /> Remove</Button>
        </Row>)}
      </div>
      <p className="panel-note">VI Launcher looks for runtimes in these folders and next to your game. Removing a folder here never deletes files.</p>
      <div className="actions">
        <Button size="sm" variant="outline" disabled={pending} onClick={() => void addRoot()}><FolderPlus size={14} /> Add runtime folder…</Button>
      </div>
    </section>

    <details className="panel advanced">
      <summary>Advanced <ChevronDown size={16} /></summary>
      <div className="setting-list">
        <Row title="Launcher memory watchdog" description="For runtimes that support it, the launcher watches available RAM, GTT and scope memory and asks for a graceful stop after repeated critical readings. Turn it off to leave all stop authority to the runtime wrapper. Applies from the next session.">
          <label className="check">
            <input type="checkbox" checked={setup.watchdogEnabled} disabled={pending}
              onChange={event => {
                const value = event.target.checked
                void run(async () => { await api.setWatchdog(value); await refresh() }, value ? 'Watchdog enabled' : 'Watchdog disabled')
              }} />
            {setup.watchdogEnabled ? 'Enabled for supported runtimes' : 'Disabled'}
          </label>
        </Row>
      </div>
      <div className="section-title advanced-title"><h2><ShieldCheck size={18} /> Host capabilities</h2><span className="good">{missingOptional.length === 0 ? 'All detected' : `${missingOptional.length} optional missing`}</span></div>
      {setup.mock ? <Empty title="Synthetic mode">Host checks are not used in mock mode.</Empty> :
        <div className="setting-list" aria-label="Host capabilities">
          {setup.health.map(cap => <Row key={cap.id} title={cap.label}
            description={cap.available ? cap.detail : `${cap.detail}${cap.hint ? ` · ${cap.hint}` : ''}`}>
            <span className={cap.available ? 'status-chip good' : 'status-chip attention'}>{cap.available ? 'Available' : 'Missing'}</span>
          </Row>)}
        </div>}
      <p className="panel-note">Missing optional capabilities never block Play. To require a systemd scope or Bubblewrap for every launch, set "execution" in host.json.</p>
    </details>
  </>
}
