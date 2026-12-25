import { Activity, ArrowUpRight, Blocks, Boxes, Check, ChevronRight, CircleCheck, CircleX, Clock3, Cpu, Gamepad2, HardDrive, Play, ShieldCheck, Square, TriangleAlert, Wrench } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, type Preflight, type Runtime, type Session, type SessionKind, type Setup, type Status, type Settings } from '@/lib/api'
import { Button } from './ui/button'
import { byHand, InstallState, NeedsNote, useInstallProgress } from './needs'
import { availablePresets, duration, Empty, formatBytes, formatDate, metric, Notice, Select, SessionLogDialog } from './shared'
import type { Preset } from '@/lib/api'
import { fallbackNotice } from '@/lib/catalogue'
import { modsApi, type ProfileView } from '@/lib/mods'

interface Props {
  setup: Setup
  runtime: Runtime | undefined
  settings: Settings | undefined
  status: Status
  pending: boolean
  onRuntime: (id: string) => void
  onPreset: (preset: Preset) => void
  onPlay: (session: SessionKind) => void
  onAcceptAndPlay: (session: SessionKind) => void
  onDiagnosticPlay: (session: SessionKind) => void
  onStop: () => void
  onPrepare: () => void
  onDiagnostics: () => void
  onSessionOptions: (keepAwake: boolean, performanceProfile: boolean) => void
  onPlayWithMods: (enabled: boolean) => void
  /** Reads the launcher's state again, after a runtime was set up. */
  refresh: () => Promise<void>
}

export const RECOVERED = 'VI Launcher closed while this session was running and found it again when it started. Stop works as usual. Live numbers and the session log come back with your next session.'

export function PlayPage({ setup, runtime, settings, status, pending, onRuntime, onPreset, onPlay, onAcceptAndPlay, onDiagnosticPlay, onStop, onPrepare, onDiagnostics, onSessionOptions, onPlayWithMods, refresh }: Props) {
  const last = status.history.find(session => session.runtimeId === runtime?.id && ['Play', 'DiagnosticPlay', 'Record', 'Capture'].includes(session.kind))
  const active = status.active
  const required = new Set(runtime?.requires ?? [])
  const missingRequired = setup.health.filter(cap => !cap.available && required.has(cap.id))
  const healthy = missingRequired.length === 0
  const currentMode = runtime?.modes.find(mode => mode.id === settings?.mode)
  const optionLabel = (id: string) => {
    const option = runtime?.options.find(option => option.id === id)
    return option?.values[settings?.options[id] ?? option.default]
  }
  // A runtime with its own settings names the place they are set, once.
  const setElsewhere = currentMode !== undefined && currentMode.upscaler !== 'Off'
    && currentMode.quality === currentMode.upscaler && currentMode.frameGeneration === currentMode.upscaler
  const graphicsSummary = currentMode && [...new Set([
    currentMode.output.replace('x', ' × '),
    optionLabel('display'),
    optionLabel('console'),
    ...(setElsewhere ? [currentMode.upscaler] : [
      currentMode.quality === 'Fixed' ? currentMode.upscaler : `${currentMode.upscaler} ${currentMode.quality}`,
      currentMode.frameGeneration === 'Off' ? 'Frame generation off' : `${currentMode.frameGeneration} ${optionLabel('fg-generator') ?? 'frame generation'}`,
    ]),
  ].filter((part): part is string => Boolean(part)))]
  const renderSize = !currentMode ? 'Preset applies on next launch'
    : setElsewhere ? currentMode.internal : `${currentMode.internal} internal render`
  const { preflight, check } = usePreflight(runtime?.id, Boolean(active))
  // One step comes before Play then: getting what the runtime needs to start.
  const missing = active ? null : preflight?.missing
  const setUp = useSetUp(runtime?.id, missing?.command, async () => { await Promise.all([refresh(), check()]) })
  const [logOpen, setLogOpen] = useState(false)
  const blocking = preflight?.checks.find(check => check.state === 'Fail')
  // A build that differs from the reviewed one, or a user runtime whose files
  // changed since it was trusted, is confirmed once, on Play.
  const confirm = Boolean(runtime?.needsAcceptance || runtime?.wrapperChanged)
  const issue = missing ? status.external : (confirm ? null : runtime?.launchIssue) || status.external || (!setup.mock && missingRequired.length > 0 && `This runtime requires ${missingRequired.map(cap => cap.label).join(', ')}. ${missingRequired.map(cap => cap.hint).filter(Boolean).join(' ')} See System below.`) || blocking?.detail
  const sessionState = active?.outcome || (status.external ? 'Runtime busy' : 'Idle')
  const mods = useMods(setup, runtime)
  // With mods on, Play is modded whenever enabled mods can load. If they
  // cannot be prepared, the launch fails with the reason instead of starting
  // without them.
  const session: SessionKind = setup.playWithMods && mods.supported && mods.enabled > 0 ? 'modded' : 'vanilla'

  return <>
    <h1 className="sr-only">Play</h1>
    <section className="hero" aria-label="Session controls">
      <div className="hero-content">
        <div className="hero-meta">
          <p className="eyebrow"><Gamepad2 size={15} /> {runtime?.name ?? 'Xbox Series'}{runtime?.family === 'Cnf' && (runtime.optIn ? ' · Experimental' : ' · Stable')}</p>
          <p className="session-state" role="status"><i className={active ? 'live' : ''} />{sessionState}</p>
        </div>
        <p className="hero-script" aria-hidden>Vice City</p>
        <h2>{active?.kind === 'PrepareShaders' ? 'Preparing shaders' : active?.kind === 'Benchmark' ? 'Benchmark running' : active ? 'Session active' : status.external ? 'Runtime busy' : missing ? 'Not set up yet' : issue || !runtime ? 'Runtime unavailable' : 'Ready to play'}</h2>
        <p className="hero-description">{active
          ? `${active.runtime} · ${active.progress?.phase ?? (status.gamePid ? 'Game process active' : active.outcome)} · ${duration(active.seconds)} elapsed`
          : runtime ? `${runtime.revision} · ${currentMode?.output.replace('x', ' × ') ?? 'Default output'}` : 'Choose an audited Xbox Series runtime.'}</p>
        {active && (active.kind === 'PrepareShaders' || active.kind === 'Benchmark') &&
          <progress className="task-progress" aria-label="Task progress" max={active.progress?.total}
            value={active.progress?.completed} />}
        {graphicsSummary && !active && <div className="mode-chips" aria-label="Current graphics mode">
          {graphicsSummary.map(part => <span key={part}>{part}</span>)}
        </div>}
        <div className="actions hero-actions">
          {active ? <>
            <Button size="lg" variant="outline" className="stop-button stop-live" onClick={onStop} disabled={pending || active.outcome === 'Stopping'}>
              <Square size={14} fill="currentColor" /> {active.outcome === 'Stopping' ? 'Stopping' : 'Stop'}
            </Button>
            <Button size="lg" variant="outline" onClick={onDiagnostics}><Activity /> Live diagnostics</Button>
          </> : <>
            {missing
              ? <Button size="lg" className="play-button" onClick={setUp.start} disabled={pending || setUp.running || byHand(missing) || Boolean(issue)}>
                <Wrench /> Set up
              </Button>
              : confirm
              ? <Button size="lg" className="play-button" onClick={() => onAcceptAndPlay(session)} disabled={pending || Boolean(issue)}>
                <ShieldCheck /> Accept &amp; Play
              </Button>
              : <Button size="lg" className="play-button" onClick={() => onPlay(session)} disabled={pending || Boolean(issue) || !runtime}>
                <Play fill="currentColor" /> Play
              </Button>}
            {runtime?.detailedTiming && <Button size="lg" variant="outline" onClick={() => onDiagnosticPlay(session)}
              disabled={pending || Boolean(issue) || confirm || Boolean(missing)}><Activity /> Diagnostic Play</Button>}
          </>}
        </div>
      </div>
    </section>
    {issue && <Notice error>{issue}</Notice>}
    {setUp.problem && <Notice error>{setUp.problem}</Notice>}
    {missing && !setUp.running && <div className="install-warning" role="note" aria-label={`What ${runtime?.name} needs`}>
      <Wrench size={20} aria-hidden />
      <div><strong>{runtime?.name} needs something more to start</strong><NeedsNote missing={missing} /></div>
    </div>}
    {setUp.running && <InstallState progress={setUp.progress} onCancel={setUp.cancel} />}
    {confirm && !issue && !missing && runtime?.hash && <Notice>
      {runtime.trust === 'official'
        ? <>This {runtime.name} executable is not the reviewed build. Accept &amp; Play trusts this exact file
          (SHA-256 <code>{runtime.hash.slice(0, 16)}…</code>) for this installation and remembers it.</>
        : <>{runtime.name} changed since you trusted it. Make sure it is safe: Accept &amp; Play trusts its files as
          they are now (executable SHA-256 <code>{runtime.hash.slice(0, 16)}…</code>) and remembers it.</>}
    </Notice>}
    {fallbackNotice(setup, runtime?.id) && <Notice>{fallbackNotice(setup, runtime?.id)}</Notice>}
    {active?.recovered && <Notice>{RECOVERED}</Notice>}
    {active?.explanation && <Notice error>{active.explanation}</Notice>}
    {!active?.explanation && active?.metrics.pressure && <Notice error>{active.metrics.pressure}</Notice>}
    {!active && last?.explanation && <Notice error>{last.explanation}</Notice>}
    {networkNotice(active ?? last, Boolean(active)) && <Notice>{networkNotice(active ?? last, Boolean(active))}</Notice>}
    {runtime && settings ? <section className="launch-bar" aria-label="Launch configuration">
      <div className="launch-field">
        <label><span className="field-label"><Blocks size={15} /> Runtime</span>
          <Select value={runtime.id} onChange={event => onRuntime(event.target.value)} disabled={pending || Boolean(active)}>
            {setup.runtimes.map(build => <option value={build.id} key={build.id}>{build.name}{build.family === 'Cnf' && (build.optIn ? ' · Experimental' : ' · Stable')}</option>)}
          </Select>
        </label>
        <p className="field-hint">{runtime.revision}</p>
      </div>
      <div className="launch-field">
        <label><span className="field-label"><Cpu size={15} /> Graphics preset</span>
          <Select value={settings.preset} onChange={event => onPreset(event.target.value as Preset)} disabled={pending || Boolean(active)}>
            {availablePresets(runtime).map(preset => <option key={preset}>{preset}</option>)}
          </Select>
        </label>
        {runtime.presets.Recommended && settings.preset !== 'Recommended'
          ? <button type="button" className="field-hint field-action" onClick={() => onPreset('Recommended')}
            disabled={pending || Boolean(active)}>Use Recommended</button>
          : <p className="field-hint">{renderSize}</p>}
      </div>
      <ModsField mods={mods} on={setup.playWithMods} onChange={onPlayWithMods} disabled={pending || Boolean(active)} />
      <div className="launch-field launch-cache">
        <span className="field-label"><HardDrive size={15} /> Shader cache</span>
        <strong className="field-value"><i className={['Present', 'Synthetic', 'Kept by the runtime'].includes(runtime.cache) ? 'live' : 'warn'} />{runtime.cache}</strong>
        {runtime.shaderPreparation
          ? <button type="button" className="field-hint field-action" disabled={pending || Boolean(active || issue)} onClick={onPrepare}>Prepare shaders</button>
          : <p className="field-hint" title={runtime.cacheCompatibility}>{preflight?.cache?.files
            ? `${formatBytes(preflight.cache.bytes)}${preflight.cache.updated ? ` · updated ${formatDate(preflight.cache.updated)}` : ''}`
            : runtime.cacheCompatibility}</p>}
      </div>
    </section> : <Empty title="No compatible runtime found">Install an audited CNF or VIctory-xmem build to enable Play.</Empty>}
    {runtime && !active && preflight && <PreflightPanel preflight={preflight} />}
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

const PREFLIGHT_INTERVAL = 15_000

/** Gets what the runtime needs to start. The click on Set up shows it first. */
function useSetUp(runtime: string | undefined, command: string | null | undefined, onDone: () => Promise<void>) {
  const [running, setRunning] = useState(false)
  const [problem, setProblem] = useState('')
  const progress = useInstallProgress(running)
  const start = async () => {
    if (!runtime) return
    setRunning(true)
    setProblem('')
    try {
      await api.setUpRuntime(runtime, command)
    } catch (error) {
      setProblem(String(error))
    }
    await onDone().catch(error => setProblem(String(error)))
    setRunning(false)
  }
  return { running, problem, progress, start: () => void start(), cancel: () => void api.cancelRuntimeInstall().catch(() => undefined) }
}

/** Polls the pre-launch checks while the page is visible and no session runs. */
function usePreflight(runtime: string | undefined, active: boolean) {
  const [preflight, setPreflight] = useState<Preflight | null>(null)
  useEffect(() => {
    if (!runtime || active) return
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
  }, [runtime, active])
  const check = () => api.preflight().then(setPreflight)
  return { preflight: preflight?.runtime === runtime ? preflight : null, check }
}

const stateIcon = { Ok: CircleCheck, Warn: TriangleAlert, Fail: CircleX }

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
        const Icon = stateIcon[check.state]
        return <li key={check.id} className={`preflight-${check.state.toLowerCase()}`}>
          <Icon size={17} aria-label={check.state === 'Ok' ? 'Ready' : check.state === 'Warn' ? 'Warning' : 'Blocking'} />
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

type Mods = { profile: string | null; enabled: number; supported: boolean; ready: boolean }

function useMods(setup: Setup, runtime: Runtime | undefined): Mods {
  const installation = runtime && setup.installations.find(item => item.runtimeId === runtime.id && item.active)?.installationId
  const supported = runtime?.contract?.capabilities.mods.state === 'available'
  const [profile, setProfile] = useState<ProfileView | null>(null)
  useEffect(() => {
    let current = true
    setProfile(null)
    if (!installation) return
    modsApi.state(installation).then(view => {
      const profiles = view.profiles?.installationId === installation ? view.profiles : null
      const active = profiles?.profiles.find(item => item.id === profiles.selected)
        ?? profiles?.profiles.find(item => item.id === 'default') ?? profiles?.profiles[0]
      if (current) setProfile(active ?? null)
    }).catch(() => undefined)
    return () => { current = false }
  }, [installation])
  return {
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
