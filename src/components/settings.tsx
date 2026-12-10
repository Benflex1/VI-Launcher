import { useEffect, useState } from 'react'
import { FolderOpen, FolderPlus, HardDrive, Plus, ShieldCheck, X } from 'lucide-react'
import { api, type Setup } from '@/lib/api'
import { describeFolder, missingFolders, type FolderNote } from '@/lib/folders'
import { Button } from './ui/button'
import { Empty, Header, Notice, PathField, Row, Select, type Run } from './shared'

type Execution = 'standard' | 'managed' | 'sandboxed'

const EXECUTION_INFO: Record<Execution, { title: string; detail: string }> = {
  standard: {
    title: 'Standard',
    detail: 'Launch the runtime directly. No Bubblewrap or systemd scope is required. The runtime’s own wrapper still applies its checks and sandbox.',
  },
  managed: {
    title: 'Managed scope',
    detail: 'Run inside a systemd user scope for reliable process cleanup and memory metrics. Requires systemd. If it cannot start, launch fails — it is never silently downgraded.',
  },
  sandboxed: {
    title: 'Sandboxed',
    detail: 'Require Bubblewrap isolation in addition to the runtime wrapper. If the sandbox cannot start, launch fails and asks you to fix the dependency or choose another mode.',
  },
}

export function SettingsPage({ setup, pending, run, refresh }: {
  setup: Setup
  pending: boolean
  run: Run
  refresh: () => Promise<void>
}) {
  const [roots, setRoots] = useState<string[]>(setup.runtimeRoots.length ? setup.runtimeRoots : [''])
  const [gameDir, setGameDir] = useState(setup.gameDirectory)
  const [execution, setExecution] = useState<Execution>(setup.execution)
  const [watchdog, setWatchdog] = useState(setup.watchdogEnabled)
  const [newRoot, setNewRoot] = useState('')
  const [checks, setChecks] = useState<Record<string, FolderNote>>({})
  const [gameNote, setGameNote] = useState<FolderNote | null>(null)
  const [missing, setMissing] = useState<string[]>([])
  const [saved, setSaved] = useState(false)

  useEffect(() => {
    setRoots(setup.runtimeRoots.length ? setup.runtimeRoots : [''])
    setGameDir(setup.gameDirectory)
    setExecution(setup.execution)
    setWatchdog(setup.watchdogEnabled)
  }, [setup.runtimeRoots, setup.gameDirectory, setup.execution, setup.watchdogEnabled])

  const validateRoot = async (path: string) => {
    if (!path.trim()) return
    const result = await api.validateDirectory(path.trim(), 'runtime')
    setChecks(current => ({ ...current, [path]: describeFolder(result, 'Ready') }))
  }

  const validateGame = async () => {
    if (!gameDir.trim()) return
    setGameNote(describeFolder(await api.validateDirectory(gameDir.trim(), 'game'), 'Game directory looks valid.'))
  }

  const create = (path: string, after: () => Promise<void>) => run(async () => {
    await api.createDirectory(path)
    await after()
  }, 'Folder created')

  /** A missing folder becomes a confirmed one-click create, never a raw error. */
  const save = (createMissing = false) => run(async () => {
    const cleanRoots = roots.map(r => r.trim()).filter(Boolean)
    const game = gameDir.trim()
    const absent = await missingFolders([
      ...cleanRoots.map(path => ({ path, kind: 'runtime' as const })),
      ...(game ? [{ path: game, kind: 'game' as const }] : []),
    ])
    if (absent.length && !createMissing) {
      setMissing(absent)
      return
    }
    for (const path of absent) await api.createDirectory(path)
    setMissing([])
    await api.saveHostSettings(cleanRoots, game || null, execution)
    setSaved(true)
    await refresh()
  }, 'Settings saved')

  const missingOptional = setup.health.filter(cap => !cap.available)

  return <>
    <Header title="Settings" description="Folders, execution and host capabilities" />
    {saved && <Notice>Settings saved. They apply to the next session.</Notice>}

    <section className="panel padded">
      <div className="section-title"><h2><FolderOpen size={18} /> Runtime folders</h2></div>
      <p className="panel-note">Folders that contain runtime installations. External folders are referenced in place; removing them from the list never deletes their files.</p>
      <div className="setting-list">
        {roots.map((root, i) => <Row key={i} title={root || `Folder ${i + 1}`} description={checks[root]?.message ?? ' '}>
          <div className="wizard-path-row">
            <PathField ariaLabel={`Runtime folder ${i + 1}`} value={root}
              onChange={value => setRoots(current => current.map((old, j) => j === i ? value : old))}
              disabled={pending} title="Select runtime folder" />
            <Button size="sm" variant="outline" disabled={pending} onClick={() => validateRoot(root)}><FolderOpen size={14} /> Check</Button>
            {checks[root]?.canCreate && <Button size="sm" variant="outline" disabled={pending}
              onClick={() => create(root.trim(), () => validateRoot(root))}><FolderPlus size={14} /> Create folder</Button>}
            {roots.length > 1 && <Button size="sm" variant="ghost" aria-label="Remove folder"
              onClick={() => setRoots(current => current.filter((_, j) => j !== i))}><X size={14} /></Button>}
          </div>
        </Row>)}
        <Row title="Add folder" description="Another location where runtimes are installed.">
          <div className="wizard-path-row">
            <PathField ariaLabel="New runtime folder" placeholder="/path/to/runtimes" value={newRoot}
              onChange={setNewRoot} disabled={pending} title="Select runtime folder" />
            <Button size="sm" variant="outline" disabled={pending || !newRoot.trim()}
              onClick={() => { setRoots(current => [...current, newRoot.trim()]); setNewRoot('') }}><Plus size={14} /> Add</Button>
          </div>
        </Row>
      </div>
    </section>

    <section className="panel padded">
      <div className="section-title"><h2><HardDrive size={18} /> Game directory</h2></div>
      <Row title="Game files location" description="Where game files such as GTA6-Build live. Leave it equal to a runtime folder unless a runtime documents a separate layout.">
        <div className="wizard-path-row">
          <PathField ariaLabel="Game directory" value={gameDir} onChange={setGameDir}
            disabled={pending} title="Select game directory" />
          <Button size="sm" variant="outline" disabled={pending} onClick={validateGame}><HardDrive size={14} /> Validate</Button>
        </div>
      </Row>
      {gameNote && <p className="panel-note">{gameNote.message}
        {gameNote.canCreate && <> <Button size="sm" variant="outline" disabled={pending}
          onClick={() => create(gameDir.trim(), validateGame)}><FolderPlus size={14} /> Create folder</Button></>}</p>}
    </section>

    <section className="panel padded">
      <div className="section-title"><h2><ShieldCheck size={18} /> Execution and protection</h2></div>
      <Row title="Execution mode" description={EXECUTION_INFO[execution].detail}>
        <Select aria-label="Execution mode" value={execution} disabled={pending}
          onChange={e => setExecution(e.target.value as Execution)}>
          <option value="standard">Standard</option>
          <option value="managed">Managed scope (systemd)</option>
          <option value="sandboxed">Sandboxed (Bubblewrap)</option>
        </Select>
      </Row>
      <p className="panel-note">Memory watchdogs are automatic for runtimes that define them and only stop launcher-owned sessions after repeated critical readings. Keep-awake and performance profile options are on the Play page.</p>
      <Row title="Launcher memory watchdog" description="When supported by the selected runtime, the launcher monitors available RAM, GTT and scope memory and can request a graceful stop after repeated critical readings. Turn off to leave all stop authority to the runtime wrapper.">
        <label className="check" title="Applies from the next session">
          <input type="checkbox" checked={watchdog} disabled={pending}
            onChange={event => {
              const value = event.target.checked
              setWatchdog(value)
              void run(async () => { await api.setWatchdog(value); await refresh() }, value ? 'Watchdog enabled' : 'Watchdog disabled')
            }} />
          {watchdog ? 'Enabled for supported runtimes' : 'Disabled'}
        </label>
      </Row>
      {missing.length > 0 && <Notice>
        {missing.length === 1 ? 'This folder does not exist yet' : 'These folders do not exist yet'}: {missing.join(', ')}.
        VI Launcher can create {missing.length === 1 ? 'it' : 'them'} for you; nothing else is changed.
      </Notice>}
      <div className="actions">
        {missing.length > 0
          ? <Button disabled={pending} onClick={() => save(true)}><FolderPlus /> Create folders and save</Button>
          : <Button disabled={pending} onClick={() => save()}>Save settings</Button>}
      </div>
    </section>

    <section className="panel padded">
      <div className="section-title"><h2>Host capabilities</h2><span className="good">{missingOptional.length === 0 ? 'All detected' : `${missingOptional.length} optional missing`}</span></div>
      {setup.mock ? <Empty title="Synthetic mode">Host checks are not used in mock mode.</Empty> :
        <ul className="wizard-list">
          {setup.health.map(cap => <li key={cap.id}>
            <strong>{cap.label}</strong>
            <span className={cap.available ? 'good' : 'attention'}>{cap.available ? 'Available' : 'Unavailable'} — {cap.detail}{!cap.available && cap.hint ? ` · ${cap.hint}` : ''}</span>
          </li>)}
        </ul>}
      <p className="panel-note">Missing optional capabilities never block Standard execution. A runtime that specifically requires a feature explains what to install before Play.</p>
    </section>
  </>
}
