import { Activity, ArrowUpRight, AudioLines, Blocks, Check, ChevronRight, Clock3, Cpu, Gamepad2, HardDrive, Play, ShieldCheck, Square, WifiOff } from 'lucide-react'
import type { Runtime, Setup, Status, Settings } from '@/lib/api'
import { Button } from './ui/button'
import { availablePresets, duration, Empty, Header, metric, Notice, Select } from './shared'
import type { Preset } from '@/lib/api'

interface Props {
  setup: Setup
  runtime: Runtime | undefined
  settings: Settings | undefined
  status: Status
  pending: boolean
  onRuntime: (id: string) => void
  onPreset: (preset: Preset) => void
  onPlay: () => void
  onDiagnosticPlay: () => void
  onStop: () => void
  onPrepare: () => void
  onDiagnostics: () => void
}

export function PlayPage({ setup, runtime, settings, status, pending, onRuntime, onPreset, onPlay, onDiagnosticPlay, onStop, onPrepare, onDiagnostics }: Props) {
  const last = status.history.find(session => session.runtimeId === runtime?.id && ['Play', 'DiagnosticPlay', 'Record', 'Capture'].includes(session.kind))
  const active = status.active
  const healthy = setup.health.every(([, ok]) => ok)
  const currentMode = runtime?.modes.find(mode => mode.id === settings?.mode)
  const optionLabel = (id: string) => {
    const option = runtime?.options.find(option => option.id === id)
    return option?.values[settings?.options[id] ?? option.default]
  }
  const graphicsSummary = currentMode && [
    currentMode.output.replace('x', ' × '),
    optionLabel('display'),
    optionLabel('console'),
    currentMode.quality === 'Fixed' ? currentMode.upscaler : `${currentMode.upscaler} ${currentMode.quality}`,
    currentMode.frameGeneration === 'Off' ? 'Frame generation off' : `${currentMode.frameGeneration} ${optionLabel('fg-generator') ?? 'frame generation'}`,
  ].filter(Boolean).join(' · ')
  const issue = runtime?.launchIssue || status.external || (!setup.mock && !healthy && 'Host requirements need attention. See System below.')
  const sessionState = active?.outcome || (status.external ? 'Runtime busy' : 'Idle')

  return <>
    <Header title="Play" actions={<div className="session-state"><i className={active ? 'live' : ''} />{sessionState}</div>} />
    <section className="hero" aria-label="Session controls">
      <div className="hero-content">
        <p className="eyebrow"><Gamepad2 size={16} /> {runtime?.name ?? 'Xbox Series'}{runtime?.family === 'Cnf' && (runtime.optIn ? ' · Experimental' : ' · Stable')}</p>
        <h2>{active?.kind === 'PrepareShaders' ? 'Preparing shaders' : active?.kind === 'Benchmark' ? 'Benchmark running' : active ? 'Session active' : status.external ? 'Runtime busy' : issue || !runtime ? 'Runtime unavailable' : 'Ready to play'}</h2>
        <p className="hero-description">{active
          ? `${active.runtime} · ${active.progress?.phase ?? (status.gamePid ? 'Game process active' : active.outcome)} · ${duration(active.seconds)} elapsed`
          : runtime ? `${runtime.revision} · ${currentMode?.output.replace('x', ' × ') ?? 'Default output'}` : 'Choose an audited Xbox Series runtime.'}</p>
        {active && (active.kind === 'PrepareShaders' || active.kind === 'Benchmark') &&
          <progress className="task-progress" aria-label="Task progress" max={active.progress?.total}
            value={active.progress?.completed} />}
        <div className="actions hero-actions">
          <Button size="lg" className="play-button" onClick={onPlay} disabled={pending || Boolean(active || issue) || !runtime}>
            <Play fill="currentColor" /> Play
          </Button>
          <Button size="lg" variant="outline" className="stop-button" onClick={onStop} disabled={pending || !active || active.outcome === 'Stopping'}>
            <Square size={14} /> Stop
          </Button>
          {runtime?.detailedTiming && <Button size="lg" variant="outline" onClick={onDiagnosticPlay}
            disabled={pending || Boolean(active || issue)}><Activity /> Diagnostic Play</Button>}
        </div>
      </div>
    </section>
    {issue && <Notice error>{issue}</Notice>}
    {active?.explanation && <Notice error>{active.explanation}</Notice>}
    {!active?.explanation && active?.metrics.pressure && <Notice error>{active.metrics.pressure}</Notice>}
    {!active && last?.explanation && <Notice error>{last.explanation}</Notice>}
    {runtime && settings ? <section className="launch-bar" aria-label="Launch configuration">
      <label><span><Blocks size={15} /> Runtime</span>
        <Select value={runtime.id} onChange={event => onRuntime(event.target.value)} disabled={pending || Boolean(active)}>
          {setup.runtimes.map(build => <option value={build.id} key={build.id}>{build.name}{build.family === 'Cnf' && (build.optIn ? ' · Experimental' : ' · Stable')}</option>)}
        </Select>
      </label>
      <div>
        <label><span><Cpu size={15} /> Graphics preset</span>
          <Select value={settings.preset} onChange={event => onPreset(event.target.value as Preset)} disabled={pending || Boolean(active)}>
            {availablePresets(runtime).map(preset => <option key={preset}>{preset}</option>)}
          </Select>
        </label>
        {runtime.presets.Recommended && settings.preset !== 'Recommended' &&
          <button type="button" className="recommended-link" onClick={() => onPreset('Recommended')}
            disabled={pending || Boolean(active)}>Use Recommended</button>}
      </div>
      <div className="launch-cache"><span><HardDrive size={15} /> Shader cache</span><strong>
        <i className={runtime.cache === 'Present' || runtime.cache === 'Synthetic' ? 'live' : 'warn'} />{runtime.cache}
      </strong>{runtime.shaderPreparation && <Button variant="ghost" size="sm" className="shader-button"
          disabled={pending || Boolean(active || issue)} onClick={onPrepare}>Prepare shaders</Button>}</div>
    </section> : <Empty title="No compatible runtime found">Install an audited CNF or VIctory-xmem build to enable Play.</Empty>}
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
        <p className="panel-note"><Clock3 size={14} />{last ? `${last.outcome} · ${last.kind === 'DiagnosticPlay' ? 'Diagnostic Play' : last.kind}` : 'No sessions recorded for this build.'}</p>
      </section>
      <section className="panel system-panel" aria-label="System">
        <div className="section-title"><h2><ShieldCheck size={18} /> System</h2><span className={healthy ? 'good' : 'attention'}>{healthy ? 'Ready' : 'Check required'}</span></div>
        {setup.mock ? <p className="panel-note"><Cpu size={15} /> Synthetic runtime and telemetry</p> : <>
          <p className="panel-note"><WifiOff size={15} /> Network isolated · read-only game mount</p>
          <p className="panel-note"><AudioLines size={15} /> 22 GiB memory cap · swap disabled</p>
        </>}
        <details className="health"><summary>Host checks <ChevronRight size={14} /></summary>
          {setup.health.map(([name, ok]) => <p key={name}>{ok ? <Check size={14} /> : <Square size={12} />}{name}<span>{ok ? 'Available' : 'Missing'}</span></p>)}
        </details>
      </section>
    </div>
    {graphicsSummary && <p className="current-mode">{graphicsSummary}</p>}
  </>
}
