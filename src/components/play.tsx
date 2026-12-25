import { Activity, ArrowUpRight, Blocks, Boxes, Check, ChevronRight, CircleX, Clock3, Cpu, FolderOpen, Gamepad2, GitMerge, HardDrive, History, Play, RefreshCw, RotateCw, ShieldCheck, SlidersHorizontal, Square, TriangleAlert, Wrench, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, type LatestSaves, type PlayState, type Preflight, type Preset, type Runtime, type Session, type SessionKind, type Setup, type Status, type Settings } from '@/lib/api'
import { ControlSelect, PresetState } from './graphics'
import { Button } from './ui/button'
import { InstallState, NeedsNote } from './needs'
import { duration, Empty, fixFor, formatBytes, formatDate, metric, Notice, Select, SessionLogDialog } from './shared'
import { fallbackNotice } from '@/lib/catalogue'
import { availablePresets, currentMode, presetNote, quickControls, resolvePreset, size, summary } from '@/lib/graphics'
import { modsApi, type ProfileView } from '@/lib/mods'

interface Props {
  setup: Setup
  runtime: Runtime | undefined
  settings: Settings | undefined
  status: Status
  /** What the page is about. Everything it offers follows from this. */
  play: PlayState
  pending: boolean
  /** The last pre-launch checks, once there are any. */
  preflight: Preflight | null
  /** More recent saves of another runtime, if there are any. */
  saves: LatestSaves | null
  onContinue: (saves: LatestSaves) => void
  onCompareSaves: (saves: LatestSaves) => void
  onDeclineSaves: (saves: LatestSaves) => void
  /** Stop or Cancel was pressed and is on its way. */
  ending: boolean
  onRuntime: (id: string) => void
  onSettings: (settings: Settings) => void
  /** Takes the last change of the settings back, if there is one. */
  onUndo?: () => void
  onPlay: (session: SessionKind) => void
  onAcceptAndPlay: (session: SessionKind) => void
  onDiagnosticPlay: (session: SessionKind) => void
  onStop: () => void
  onPrepare: () => void
  onDiagnostics: () => void
  onSessionOptions: (keepAwake: boolean, performanceProfile: boolean) => void
  onPlayWithMods: (enabled: boolean) => void
  /** Gets what the runtime needs. `command` is the one that was shown for packages. */
  onSetUp: (command: string | null) => void
  onCheckAgain: () => void
  onFindGame: () => void
  open: (page: 'Graphics' | 'Runtimes' | 'Mods' | 'Saves' | 'Settings') => void
}

export const RECOVERED = 'VI Launcher closed while this session was running and found it again when it started. Stop works as usual. Live numbers and the session log come back with your next session.'

/** Every title of the hero. qa/layout-check.mjs measures them all. */
export const headlines = {
  ready: 'Ready to play', running: 'Session active', benchmark: 'Benchmark running', stopping: 'Stopping',
  start: 'Starting', setUp: 'Setting up', shaders: 'Preparing shaders', setupMissing: 'Not set up yet',
  ended: 'Ended with an error', notStarted: 'Could not start', busy: 'Runtime busy',
  accept: 'Runtime changed', gameFolder: 'Game files missing', runtimes: 'Runtime unavailable', checkAgain: 'Not ready yet',
}

function headline(play: PlayState, active: Session | null) {
  switch (play.state) {
    case 'running': return active?.kind === 'Benchmark' ? headlines.benchmark : headlines.running
    case 'preparing': return headlines[play.task]
    case 'failed': return play.session ? headlines.ended : headlines.notStarted
    case 'blocked': return headlines[play.fix ?? 'busy']
    default: return headlines[play.state]
  }
}

const labels: Record<PlayState['state'], string> = {
  ready: 'Idle', running: 'Running', stopping: 'Stopping', preparing: 'Preparing',
  setupMissing: 'Needs attention', failed: 'Needs attention', blocked: 'Needs attention',
}

export function PlayPage({ setup, runtime, settings, status, play, preflight, saves, pending, ending, onContinue, onCompareSaves, onDeclineSaves, onRuntime, onSettings, onUndo, onPlay, onAcceptAndPlay, onDiagnosticPlay, onStop, onPrepare, onDiagnostics, onSessionOptions, onPlayWithMods, onSetUp, onCheckAgain, onFindGame, open }: Props) {
  const last = status.history.find(session => session.runtimeId === runtime?.id && ['Play', 'DiagnosticPlay', 'Record', 'Capture'].includes(session.kind))
  const active = status.active
  const required = new Set(runtime?.requires ?? [])
  const healthy = !setup.health.some(cap => !cap.available && required.has(cap.id))
  const mode = runtime && settings && currentMode(runtime, settings)
  const [logOpen, setLogOpen] = useState(false)
  const mods = useMods(setup, runtime)
  // A set-up does not keep the user from choosing another runtime.
  const under = play.state === 'running' || play.state === 'stopping' || (play.state === 'preparing' && play.task !== 'setUp')
  const locked = pending || under
  // Which session Play starts is not known before the mods are.
  const undecidedMods = setup.playWithMods && mods.supported && !mods.known
  const undecided = pending || undecidedMods
  const canPlay = play.state === 'ready' || play.state === 'failed'
  // Backend errors name the page where they are fixed.
  const failedFix = play.state === 'failed' ? fixFor(play.reason) : undefined
  // With mods on, Play is modded whenever enabled mods can load. If they
  // cannot be prepared, the launch fails with the reason instead of starting
  // without them.
  const session: SessionKind = setup.playWithMods && mods.supported && mods.enabled > 0 ? 'modded' : 'vanilla'
  // A modded Play has its own saves. While something is under way, or before
  // there is a runtime to play, the saves can wait.
  const offered = !undecidedMods && session === 'vanilla'
    && (canPlay || play.state === 'setupMissing' || (play.state === 'blocked' && play.fix === 'accept'))

  return <>
    <h1 className="sr-only">Play</h1>
    <section className="hero" aria-label="Session controls">
      <div className="hero-content">
        <div className="hero-meta">
          <p className="eyebrow"><Gamepad2 size={15} /> {runtime?.name ?? 'Xbox Series'}{runtime?.family === 'Cnf' && (runtime.optIn ? ' · Experimental' : ' · Stable')}</p>
          <p className="session-state" role="status"><i className={under ? 'live' : ''} />{labels[play.state]}</p>
        </div>
        <p className="hero-script" aria-hidden>Vice City</p>
        <h2>{headline(play, active)}</h2>
        <p className="hero-description">{active
          ? [active.runtime, play.state === 'running' && active.metrics.realFps !== null && `${metric(active.metrics.realFps)} FPS`, `${duration(active.seconds)} elapsed`].filter(Boolean).join(' · ')
          : runtime ? `${runtime.revision} · ${mode ? size(mode.output) : 'Default output'}` : 'Choose an audited Xbox Series runtime.'}</p>
        {play.state === 'preparing' && <InstallState progress={play} />}
        {play.state === 'preparing' && play.phase.startsWith('Preparing shaders')
          && <p className="hero-note">Only the first time with a new version or graphics driver. Cancel keeps what is done.</p>}
        {play.state === 'running' && active?.kind === 'Benchmark' &&
          <progress className="task-progress" aria-label="Task progress" max={active.progress?.total}
            value={active.progress?.completed} />}
        {runtime && settings && !under && play.state !== 'preparing' && <div className="mode-chips" aria-label="Current graphics mode">
          {summary(runtime, settings).map(part => <span key={part}>{part}</span>)}
        </div>}
        <div className="actions hero-actions">
          <MainAction play={play} pending={play.state === 'setupMissing' ? pending : undecided} ending={ending} onStop={onStop} onCheckAgain={onCheckAgain} onFindGame={onFindGame} open={open} onSetUp={onSetUp}
            onPlay={() => onPlay(session)} onAcceptAndPlay={() => onAcceptAndPlay(session)} />
          {active && <Button size="lg" variant="outline" onClick={onDiagnostics}><Activity /> Live diagnostics</Button>}
          {canPlay && runtime?.detailedTiming && <Button size="lg" variant="outline" onClick={() => onDiagnosticPlay(session)}
            disabled={undecided}><Activity /> Diagnostic Play</Button>}
        </div>
      </div>
    </section>
    {play.state === 'blocked' && play.fix !== 'accept' && <Notice error>{play.reason}</Notice>}
    {play.state === 'failed' && <Notice error>{play.reason}
      {failedFix && <button type="button" className="field-action inline-action" onClick={() => open(failedFix.page)}>{failedFix.label}</button>}
      {play.session && last?.id === play.session && last.hasLog
        && <button type="button" className="field-action inline-action" onClick={() => setLogOpen(true)}>View log</button>}
    </Notice>}
    {play.state === 'setupMissing' && <div className="install-warning" role="note" aria-label={`What ${runtime?.name} needs`}>
      <Wrench size={20} aria-hidden />
      <div><strong>{runtime?.name} needs something more to start</strong><NeedsNote missing={play.missing} /></div>
    </div>}
    {play.state === 'blocked' && play.fix === 'accept' && runtime?.hash && <Notice>
      {runtime.trust === 'official'
        ? <>This {runtime.name} executable is not the reviewed build. Accept &amp; Play trusts this exact file
          (SHA-256 <code>{runtime.hash.slice(0, 16)}…</code>) for this installation and remembers it.</>
        : <>{runtime.name} changed since you trusted it. Make sure it is safe: Accept &amp; Play trusts its files as
          they are now (executable SHA-256 <code>{runtime.hash.slice(0, 16)}…</code>) and remembers it.</>}
    </Notice>}
    {runtime && saves && offered && <section className="saves-offer" aria-label="Your latest saves">
      <History size={20} aria-hidden />
      <div><strong>Your latest saves are in {saves.name}</strong>
        <p>Saved {formatDate(saves.saved)}. {saves.held === null ? `${runtime.name} has no progress yet.`
          : saves.review ? `${runtime.name} went on from another point, last saved ${formatDate(saves.held)}.`
            : `${runtime.name} was last saved ${formatDate(saves.held)}.`}</p></div>
      <div className="actions">
        <Button variant="ghost" disabled={pending} onClick={() => onDeclineSaves(saves)}>Not now</Button>
        {saves.review
          ? <Button variant="outline" disabled={pending} onClick={() => onCompareSaves(saves)}><GitMerge /> Compare saves</Button>
          : <Button variant="outline" disabled={pending} onClick={() => onContinue(saves)}><GitMerge /> Continue with your latest saves</Button>}
      </div>
    </section>}
    {fallbackNotice(setup, runtime?.id) && <Notice>{fallbackNotice(setup, runtime?.id)}</Notice>}
    {active?.recovered && <Notice>{RECOVERED}</Notice>}
    {active?.explanation && <Notice error>{active.explanation}</Notice>}
    {!active?.explanation && active?.metrics.pressure && <Notice error>{active.metrics.pressure}</Notice>}
    {networkNotice(active ?? last, Boolean(active)) && <Notice>{networkNotice(active ?? last, Boolean(active))}</Notice>}
    {runtime && settings ? <section className="launch-bar" aria-label="Launch configuration">
      <div className="launch-field">
        <label><span className="field-label"><Blocks size={15} /> Runtime</span>
          <Select value={runtime.id} onChange={event => onRuntime(event.target.value)} disabled={locked}>
            {setup.runtimes.map(build => <option value={build.id} key={build.id}>{build.name}{build.family === 'Cnf' && (build.optIn ? ' · Experimental' : ' · Stable')}</option>)}
          </Select>
        </label>
        <p className="field-hint">{runtime.revision}</p>
      </div>
      <ModsField mods={mods} on={setup.playWithMods} onChange={onPlayWithMods} disabled={locked} />
      <div className="launch-field launch-cache">
        <span className="field-label"><HardDrive size={15} /> Shader cache</span>
        <strong className="field-value"><i className={['Present', 'Synthetic', 'Kept by the runtime'].includes(runtime.cache) ? 'live' : 'warn'} />{runtime.cache}</strong>
        {runtime.shaderPreparation
          ? <button type="button" className="field-hint field-action" disabled={pending || !canPlay} onClick={onPrepare}>Prepare shaders</button>
          : <p className="field-hint" title={runtime.cacheCompatibility}>{preflight?.cache?.files
            ? `${formatBytes(preflight.cache.bytes)}${preflight.cache.updated ? ` · updated ${formatDate(preflight.cache.updated)}` : ''}`
            : runtime.cacheCompatibility}</p>}
      </div>
    </section> : <Empty title="No compatible runtime found">Install an audited CNF or VIctory-xmem build to enable Play.</Empty>}
    {runtime && settings && <QuickSettings runtime={runtime} settings={settings} disabled={locked}
      change={onSettings} undo={onUndo} more={() => open('Graphics')} />}
    {runtime && canPlay && preflight && <PreflightPanel preflight={preflight} />}
    <div className="play-bottom">
      <section className="panel last-session">
        <div className="section-title"><h2><Activity size={18} /> Last session</h2>
          <Button variant="ghost" size="sm" onClick={onDiagnostics}>Diagnostics <ArrowUpRight size={14} /></Button>
        </div>
        <div className="stat-strip">
          <div><span>Real FPS</span><strong>{metric(last?.metrics.realFps)}</strong></div>
          <div><span>Frame time</span><strong>{metric(last?.metrics.frameMs, 'ms')}</strong></div>
          <div><span>Duration</span><strong>{last ? duration(last.seconds) : '—'}</strong></div>
        </div>
        <p className="panel-note"><Clock3 size={14} />{last ? `${last.outcome} · ${last.kind === 'DiagnosticPlay' ? 'Diagnostic Play' : last.kind}` : 'No sessions recorded for this build.'}
          {last?.hasLog && <button type="button" className="field-action inline-action" onClick={() => setLogOpen(true)}>View log</button>}</p>
        {last?.explanation && play.state !== 'failed' && <p className="panel-note"><TriangleAlert size={14} />{last.explanation}</p>}
        {logOpen && last && <SessionLogDialog session={last} onClose={() => setLogOpen(false)} />}
      </section>
      <section className="panel system-panel" aria-label="System">
        <div className="section-title"><h2><ShieldCheck size={18} /> System</h2><span className={healthy ? 'good' : 'attention'}>{healthy ? 'Ready' : 'Check required'}</span></div>
        {setup.mock && <p className="panel-note"><Cpu size={15} /> Synthetic runtime and telemetry</p>}
        <div className="session-options" role="group" aria-label="During gameplay">
          <label className="check" title={setup.keepAwakeAvailable ? undefined : 'kde-inhibit or systemd-inhibit is not installed'}>
            <input type="checkbox" checked={setup.keepAwake} disabled={pending || !setup.keepAwakeAvailable}
              onChange={event => onSessionOptions(event.target.checked, setup.performanceProfile)} />
            Keep the screen awake while playing
          </label>
          <label className="check" title={setup.performanceAvailable ? 'Applies from the next session' : 'power-profiles-daemon is not installed'}>
            <input type="checkbox" checked={setup.performanceProfile} disabled={pending || !setup.performanceAvailable}
              onChange={event => onSessionOptions(setup.keepAwake, event.target.checked)} />
            Use the performance power profile while playing
          </label>
          {setup.mock && <p>Not applied to synthetic sessions.</p>}
        </div>
        <details className="health"><summary>Host checks <ChevronRight size={14} /></summary>
          <p title="Selected GPU"><Cpu size={14} />{setup.gpuName ?? 'No GPU memory counters'}<span>GPU</span></p>
          <p title={setup.runtimeRoot}><HardDrive size={14} />{setup.runtimeRoot}<span>Runtime folder</span></p>
          {setup.gameDirectory !== setup.runtimeRoot && <p title={setup.gameDirectory}><HardDrive size={14} />{setup.gameDirectory}<span>Game folder</span></p>}
          {setup.health.map(cap => <p key={cap.id} title={cap.detail}>{cap.available ? <Check size={14} /> : <Square size={12} />}{cap.label}<span>{cap.available ? 'Available' : 'Missing'}{required.has(cap.id) ? ' · required' : ''}</span></p>)}
        </details>
      </section>
    </div>
  </>
}

/** The settings of the Graphics page that are changed most. */
function QuickSettings({ runtime, settings, disabled, change, undo, more }: {
  runtime: Runtime; settings: Settings; disabled: boolean
  change: (settings: Settings) => void; undo?: () => void; more: () => void
}) {
  return <section className="panel padded" aria-label="Quick settings">
    <div className="section-title"><h2><SlidersHorizontal size={18} /> Quick settings</h2>
      <Button variant="ghost" size="sm" onClick={more}>All graphics settings <ArrowUpRight size={14} /></Button>
    </div>
    <div className="quick-fields">
      <label><span className="field-label">Graphics preset</span>
        <Select value={settings.preset} disabled={disabled}
          onChange={event => change(resolvePreset(runtime, settings, event.target.value as Preset))}>
          {availablePresets(runtime, settings.preset).map(preset => <option key={preset}>{preset}</option>)}
        </Select>
      </label>
      {quickControls(runtime, settings).map(control => <label key={control.id} title={control.description}>
        <span className="field-label">{control.label}</span>
        <ControlSelect control={control} disabled={disabled} change={change} />
      </label>)}
    </div>
    <PresetState runtime={runtime} settings={settings} disabled={disabled} change={change} undo={undo}>
      {presetNote(runtime, settings.preset)}
    </PresetState>
  </section>
}

/** It appears under the pointer that just pressed Play, so the second half of
 * a double click does not count. */
function Cancel({ disabled, onClick }: { disabled: boolean; onClick: () => void }) {
  const [since] = useState(() => Date.now())
  return <Button size="lg" variant="outline" className="cancel-button" disabled={disabled}
    onClick={() => { if (Date.now() - since > 500) onClick() }}><X /> Cancel</Button>
}

/** The one thing to do next. */
function MainAction({ play, pending, ending, onPlay, onAcceptAndPlay, onSetUp, onStop, onCheckAgain, onFindGame, open }: {
  play: PlayState; pending: boolean; ending: boolean
  onPlay: () => void; onAcceptAndPlay: () => void
} & Pick<Props, 'onSetUp' | 'onStop' | 'onCheckAgain' | 'onFindGame' | 'open'>) {
  const main = { size: 'lg', className: 'play-button', disabled: pending } as const
  switch (play.state) {
    case 'ready': return <Button {...main} onClick={onPlay}><Play fill="currentColor" /> Play</Button>
    case 'failed': return <Button {...main} onClick={onPlay}><RotateCw /> Retry</Button>
    case 'setupMissing': return <Button {...main} onClick={() => onSetUp(play.missing.command)}><Wrench /> Set up</Button>
    // Both work while the rest of the page waits.
    case 'preparing': return <Cancel disabled={ending} onClick={onStop} />
    case 'running':
    case 'stopping': return <Button size="lg" variant="outline" className="stop-button stop-live" onClick={onStop} disabled={ending || play.state === 'stopping'}>
      <Square size={14} fill="currentColor" /> {play.state === 'stopping' ? 'Stopping' : 'Stop'}
    </Button>
    case 'blocked': switch (play.fix) {
      case 'accept': return <Button {...main} onClick={onAcceptAndPlay}><ShieldCheck /> Accept &amp; Play</Button>
      case 'gameFolder': return <Button {...main} onClick={onFindGame}><FolderOpen /> Find the game</Button>
      case 'runtimes': return <Button {...main} onClick={() => open('Runtimes')}><Boxes /> Choose a runtime</Button>
      case 'checkAgain': return <Button {...main} onClick={onCheckAgain}><RefreshCw /> Check again</Button>
      case null: return <Button {...main} disabled><Play fill="currentColor" /> Play</Button>
    }
  }
}

const PREFLIGHT_INTERVAL = 15_000

/** Polls the pre-launch checks while Play is open and no session runs. They
 * take a third of a second, so the last ones stay for the next visit. */
export function usePreflight(runtime: string | undefined, wanted: boolean) {
  const [preflight, setPreflight] = useState<Preflight | null>(null)
  useEffect(() => {
    if (!runtime || !wanted) return
    let canceled = false
    let timer: ReturnType<typeof setTimeout>
    const poll = async () => {
      try {
        if (document.visibilityState === 'visible') {
          const next = await api.preflight()
          if (!canceled) setPreflight(next)
        }
      } catch {
        // Keep the last result. A failed probe never blocks Play on its own.
      } finally {
        if (!canceled) timer = setTimeout(poll, PREFLIGHT_INTERVAL)
      }
    }
    void poll()
    return () => { canceled = true; clearTimeout(timer) }
  }, [runtime, wanted])
  return preflight?.runtime === runtime ? preflight : null
}

/** Asks for more recent saves whenever Play opens, the runtime changes or a
 * session ended. An answer counts only for the runtime it was given for. */
export function useLatestSaves(runtime: Runtime | undefined, wanted: boolean) {
  const [saves, setSaves] = useState<LatestSaves | null>(null)
  const [turn, setTurn] = useState(0)
  const [id, root] = [runtime?.id, runtime?.root]
  useEffect(() => {
    if (!id || !wanted) return
    let canceled = false
    // Without an answer there is nothing to offer, and Play works as before.
    api.latestSaves().catch(() => null).then(next => { if (!canceled) setSaves(next) })
    return () => { canceled = true }
  }, [id, root, wanted, turn])
  return { saves: saves?.target === runtime?.profile ? saves : null, askAgain: () => { setSaves(null); setTurn(turn => turn + 1) } }
}

/** Shown only when a pre-launch check needs attention, and only those checks. */
function PreflightPanel({ preflight }: { preflight: Preflight }) {
  const attention = preflight.checks.filter(check => check.state !== 'Ok')
  if (!attention.length) return null
  return <section className="panel preflight" aria-label="Before you play">
    <div className="section-title"><h2>Before you play</h2>
      <span className="attention">{attention.length} to check</span>
    </div>
    <ul>
      {attention.map(check => {
        const Icon = check.state === 'Fail' ? CircleX : TriangleAlert
        return <li key={check.id} className={`preflight-${check.state.toLowerCase()}`}>
          <Icon size={17} aria-label={check.state === 'Fail' ? 'Blocking' : 'Warning'} />
          <div><strong>{check.label}</strong><p>{check.detail}</p></div>
        </li>
      })}
    </ul>
  </section>
}

/** The mods Play would load for the selected runtime: the active profile of
 * its installation. Mods load only where the runtime contract reports
 * verified support; the backend checks everything again at launch. */
export const MODDED_UNAVAILABLE = 'This runtime cannot load mods. Play starts without them.'

type Mods = { known: boolean; profile: string | null; enabled: number; supported: boolean; ready: boolean }

function useMods(setup: Setup, runtime: Runtime | undefined): Mods {
  const installation = runtime && setup.installations.find(item => item.runtimeId === runtime.id && item.active)?.installationId
  const supported = runtime?.contract?.capabilities.mods.state === 'available'
  const [profile, setProfile] = useState<ProfileView | null>(null)
  const [read, setRead] = useState<string>()
  useEffect(() => {
    let current = true
    setProfile(null)
    setRead(undefined)
    if (!installation) return
    modsApi.state(installation).then(view => {
      const profiles = view.profiles?.installationId === installation ? view.profiles : null
      const active = profiles?.profiles.find(item => item.id === profiles.selected)
        ?? profiles?.profiles.find(item => item.id === 'default') ?? profiles?.profiles[0]
      if (current) setProfile(active ?? null)
    }).catch(() => undefined).finally(() => { if (current) setRead(installation) })
    return () => { current = false }
  }, [installation])
  return {
    known: !installation || read === installation,
    profile: profile?.name ?? null,
    enabled: profile?.mods.filter(mod => mod.enabled).length ?? 0,
    supported,
    ready: Boolean(profile?.plan.deployable),
  }
}

function ModsField({ mods, on, onChange, disabled }: {
  mods: Mods; on: boolean; onChange: (on: boolean) => void; disabled: boolean
}) {
  const usable = mods.supported && mods.enabled > 0
  const hint = !mods.enabled ? 'No mods enabled'
    : !mods.supported ? MODDED_UNAVAILABLE
      : !on ? 'Play starts without mods'
        : mods.ready ? `${mods.profile} · its own saves` : 'Mods need attention on the Mods page'
  return <div className="launch-field">
    <label><span className="field-label"><Boxes size={15} /> Mods</span>
      <Select value={usable && on ? 'on' : 'off'} onChange={event => onChange(event.target.value === 'on')} disabled={disabled || !usable}>
        <option value="on">{mods.enabled ? `On · ${mods.enabled} mod${mods.enabled === 1 ? '' : 's'}` : 'On'}</option>
        <option value="off">Off</option>
      </Select>
    </label>
    <p className="field-hint">{hint}</p>
  </div>
}

/** Says when a session that should have run offline kept network access. */
export function networkNotice(session: Session | null | undefined, running: boolean): string | null {
  const network = session?.network
  if (network?.state !== 'open') return null
  const when = running ? 'The game has' : 'The last session had'
  switch (network.reason) {
    case 'setup':
      return `${when} network access, because umu-launcher had to download its runtime first. The next Play runs the game without network.`
    case 'no-bubblewrap':
      return `${when} network access, because bubblewrap is not installed. Install the bubblewrap package to play without network.`
    case 'no-namespace':
      return `${when} network access, because bubblewrap cannot create a network namespace on this system (unprivileged user namespaces may be turned off). The session log has bubblewrap's message.`
  }
}
