import { Activity, Camera, CircleDot, Download, FileText, Radio, RefreshCw, Square, Terminal } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { api, type Artifact, type Benchmark, type Kind, type Metrics, type Runtime, type Settings, type Status, type Session } from '@/lib/api'
import { Button } from './ui/button'
import { duration, Empty, formatBytes, formatDate, Header, metric, Notice, Select, type Run } from './shared'

const tabs = ['Live', 'Sessions', 'Benchmarks', 'Recordings'] as const
type Tab = typeof tabs[number]

export function DiagnosticsPage({ status, runtime, settings, pending, launchIssue, onLaunch, onStop, run }: {
  status: Status; runtime?: Runtime; settings?: Settings; pending: boolean
  launchIssue: boolean; onLaunch: (kind: Kind) => void; onStop: () => void; run: Run
}) {
  const [tab, setTab] = useState<Tab>('Live')
  const [filter, setFilter] = useState('')
  const [follow, setFollow] = useState(true)
  const [points, setPoints] = useState<Metrics[]>([])
  const logsRef = useRef<HTMLPreElement>(null)
  const latestMetrics = useRef<Metrics | undefined>(undefined)
  const active = status.active
  const metrics = active?.metrics
  const logs = status.logs.filter(line => line.toLowerCase().includes(filter.toLowerCase())).slice(-120)
  useEffect(() => { latestMetrics.current = metrics }, [metrics])
  useEffect(() => {
    setPoints([])
    if (!active?.id || tab !== 'Live') return
    const handle = window.setInterval(() => {
      const sample = latestMetrics.current
      if (sample && document.visibilityState === 'visible') setPoints(prev => [...prev.slice(-39), sample])
    }, 750)
    return () => window.clearInterval(handle)
  }, [active?.id, tab])
  useEffect(() => {
    if (follow && logsRef.current) logsRef.current.scrollTop = logsRef.current.scrollHeight
  }, [status.logs, follow, tab])
  const recordable = Boolean(settings && runtime?.recordingModes.includes(settings.mode) &&
    runtime.recordingUnsupportedOptions.every(id => {
      const current = settings.options[id]
      const option = runtime.options.find(option => option.id === id)
      const mode = runtime.modes.find(mode => mode.id === settings.mode)
      return current === undefined || current === option?.default ||
        (option?.requiresFrameGeneration && mode?.frameGeneration === 'Off')
    }))

  return <>
    <Header title="Diagnostics" description={active ? `${active.runtime} · ${active.outcome}` : 'Session telemetry and recorded results'}
      actions={active && <Button variant="outline" disabled={pending || active.outcome === 'Stopping'} onClick={onStop}><Square /> Stop session</Button>} />
    <div className="segmented tabbar" aria-label="Diagnostics section">
      {tabs.map(name => <button key={name} type="button" aria-pressed={tab === name} onClick={() => setTab(name)}>{name}</button>)}
    </div>
    {tab === 'Live' && <>
      <section className="panel padded telemetry">
        <div className="section-title"><h2><Activity size={18} /> Session telemetry</h2>{active?.synthetic && <span className="attention">Synthetic</span>}</div>
        <div className="metrics-grid">
          {[
            ['Real FPS', metric(metrics?.realFps)],
            ['Generated FPS', metric(metrics?.generatedFps)],
            ['1% low', metric(metrics?.frameStats?.lowOne, 'FPS')],
            ['0.1% low', metric(metrics?.frameStats?.lowTenth, 'FPS')],
            ['Hitches ≥50 ms', metrics?.frameStats?.hitches ?? '—'],
            ['Frame time', metric(metrics?.frameMs, 'ms')],
            ['Scope RAM', formatBytes(metrics?.ramBytes)],
            ['Available RAM', formatBytes(metrics?.hostAvailable)],
            ['Host PSI full · 10s', metrics?.hostPsiFull == null ? '—' : `${metrics.hostPsiFull.toFixed(2)}%`],
            ['Device VRAM', formatBytes(metrics?.vramBytes)],
            ['Device GTT', formatBytes(metrics?.gttBytes)],
          ].map(([label, value]) => <div key={label}><span>{label}</span><strong>{value}</strong></div>)}
        </div>
        {metrics?.pressure && <Notice error>{metrics.pressure}</Notice>}
        <div className="telemetry-charts">
          <MetricChart title="Frame time" points={points.map(point => point.frameMs)} unit="ms" value={metric(metrics?.frameMs, 'ms')} />
          <MetricChart title="VRAM" points={points.map(point => point.vramBytes)} total={metrics?.vramTotal} unit="GiB"
            value={formatBytes(metrics?.vramBytes)} />
          <MetricChart title="GTT" points={points.map(point => point.gttBytes)} total={metrics?.gttTotal} unit="GiB"
            value={formatBytes(metrics?.gttBytes)} />
        </div>
        {(metrics?.scopeAnonBytes != null || metrics?.hostSwapInPages != null) && <details className="build-details">
          <summary>Memory counters</summary>
          <div className="metrics-grid">
            <div><span>Scope anonymous</span><strong>{formatBytes(metrics?.scopeAnonBytes)}</strong></div>
            <div><span>Scope file-backed</span><strong>{formatBytes(metrics?.scopeFileBytes)}</strong></div>
            <div><span>Host swap in · pages/sample</span><strong>{metrics?.hostSwapInPages ?? '—'}</strong></div>
            <div><span>Host swap out · pages/sample</span><strong>{metrics?.hostSwapOutPages ?? '—'}</strong></div>
          </div>
          <p>Host swap counters cover the whole system. Scope memory excludes unrelated processes.</p>
        </details>}
        <p className="panel-note">Lows and hitches use the last 2,048 real-frame intervals. VRAM and GTT are device-wide.</p>
      </section>
      <section className="panel log-panel">
        <div className="section-title"><h2><Terminal size={18} /> Live log</h2>
          <div className="actions">
            <input aria-label="Filter logs" className="text-input" placeholder="Filter logs" value={filter} onChange={event => setFilter(event.target.value)} />
            <label className="check"><input type="checkbox" checked={follow} onChange={event => setFollow(event.target.checked)} /> Follow</label>
          </div>
        </div>
        <pre ref={logsRef} tabIndex={0} aria-label="Runtime log">{logs.length ? logs.join('\n') : filter ? 'No matching log lines.' : 'Session output will appear here.'}</pre>
      </section>
    </>}
    {tab === 'Sessions' && <Sessions history={status.history} pending={pending} run={run} />}
    {tab === 'Benchmarks' && <Benchmarks pending={pending} run={run} runtime={runtime} active={active} launchIssue={launchIssue} onLaunch={onLaunch} onStop={onStop} />}
    {tab === 'Recordings' && <Recordings pending={pending} run={run} active={active} launchIssue={launchIssue}
      capture={Boolean(runtime?.capture)} recordable={recordable} runtime={runtime} onLaunch={onLaunch} />}
  </>
}

function MetricChart({ title, points, total, value, unit }: {
  title: string; points: (number | null)[]; total?: number | null; value: string; unit: 'ms' | 'GiB'
}) {
  const values = points.filter((sample): sample is number => sample != null)
  const scale = unit === 'GiB' ? 1024 ** 3 : 1
  const headroom = Math.max(total ?? 0, ...values, scale)
  const ceiling = total || Math.ceil(headroom / (unit === 'ms' ? 10 : scale)) * (unit === 'ms' ? 10 : scale)
  const axis = (value: number) => Number((value / scale).toFixed(1))
  let previousMissing = true
  const trace = points.map((point, index) => {
    if (point == null) { previousMissing = true; return '' }
    const start = previousMissing
    previousMissing = false
    return `${start ? 'M' : 'L'} ${240 - (points.length - 1 - index) * 240 / 39} ${60 - Math.min(point / ceiling, 1) * 58}`
  }).join(' ')
  return <section className="metric-chart" aria-label={`${title} history`}>
    <div><strong>{title}</strong><span>{total ? `${value} / ${formatBytes(total)}` : value}</span></div>
    <div className="plot-area">
      <div className="plot-axis"><span>{axis(ceiling)} {unit}</span><span>{axis(ceiling / 2)}</span><span>0</span></div>
      <div className="plot-body">
        <svg viewBox="0 0 240 60" preserveAspectRatio="none" role="img" aria-label={`${title} over 30 seconds. Latest ${value}`}>
          <path className="plot-grid" d="M0 1H240 M0 30H240 M0 59H240 M120 0V60" />
          <path className="plot-line" d={trace} />
        </svg>
        <div className="plot-times"><span>−30 s</span><span>−15 s</span><span>Now</span></div>
      </div>
    </div>
  </section>
}

function Sessions({ history, pending, run }: { history: Session[]; pending: boolean; run: Run }) {
  const [comparison, setComparison] = useState<string[]>([])
  const [exported, setExported] = useState('')
  const selected = history.filter(session => comparison.includes(session.id))
  const comparable = selected.length === 2 && selected.every(session =>
    session.synthetic === selected[0].synthetic && session.runtimeId === selected[0].runtimeId &&
    session.revision === selected[0].revision && session.kind === selected[0].kind &&
    session.outcome !== 'Failed' && session.metrics.realFps != null
  )
  return <section className="panel padded">
    <div className="section-title"><h2><FileText size={18} /> Session history</h2><span>Select two sessions to compare</span></div>
    {selected.length === 2 && <Notice>
      {comparable
        ? `${selected[0].graphicsMode} · ${metric(selected[0].metrics.realFps, 'FPS')} / ${selected[1].graphicsMode} · ${metric(selected[1].metrics.realFps, 'FPS')}. Gameplay conditions can vary.`
        : 'Comparison requires two sessions from the same build and session type with valid FPS samples.'}
    </Notice>}
    {exported && <Notice>Report saved to {exported}</Notice>}
    {history.map(session => <div key={session.id} className="flat-row session-row">
      <label className="check"><input type="checkbox" aria-label={`Compare ${session.runtime} ${formatDate(session.started)}`}
        checked={comparison.includes(session.id)} onChange={event => setComparison(prev => event.target.checked
          ? [...prev.slice(-1), session.id] : prev.filter(id => id !== session.id))} /></label>
      <div className="flex-1"><strong>{session.runtime}</strong><p>{formatDate(session.started)} · {duration(session.seconds)} · {session.kind} · {session.graphicsMode}</p></div>
      <div><strong className={session.outcome === 'Failed' ? 'text-danger' : ''}>{session.outcome}</strong>
        <p>{session.explanation ?? (session.outcome === 'Failed' ? `Exit ${session.exitCode ?? 'signal'}` : metric(session.metrics.realFps, 'FPS'))}</p>
      </div>
      <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(async () => setExported(await api.export(session.id)))}><Download /> Export report</Button>
    </div>)}
    {!history.length && <Empty title="No completed sessions" />}
  </section>
}

function comparisonIssue(a: Benchmark, b: Benchmark) {
  if (a.id === b.id) return 'Choose two different runs.'
  if (a.suite !== b.suite) return 'CNF and Victory report frames differently. Compare runs within the same suite.'
  if (!a.valid || !b.valid || !a.fps || !b.fps) return 'Both runs need valid measurements.'
  const conditions = [
    ['workload', a.workload, b.workload], ['backend', a.backend, b.backend],
    ['pacing', a.pacing, b.pacing], ['profile', a.profile, b.profile],
    ['FPS source', a.source, b.source], ['executable', a.exeHash, b.exeHash],
    ['cache', a.cacheSet, b.cacheSet],
  ]
  const missing = conditions.filter(([, left, right]) => !left || !right).map(([label]) => label)
  if (missing.length) return `Run conditions are incomplete: ${missing.join(', ')}.`
  const changed = conditions.filter(([, left, right]) => left !== right).map(([label]) => label)
  if (!a.window || !b.window) return 'The measurement window is missing.'
  if (Math.abs(a.window - b.window) > 1) changed.push('measurement window')
  return changed.length ? `Run conditions differ: ${changed.join(', ')}.` : null
}

function Benchmarks({ pending, run, runtime, active, launchIssue, onLaunch, onStop }: {
  pending: boolean; run: Run; runtime?: Runtime; active: Session | null; launchIssue: boolean
  onLaunch: (kind: Kind) => void; onStop: () => void
}) {
  const [items, setItems] = useState<Benchmark[]>([])
  const [left, setLeft] = useState('')
  const [right, setRight] = useState('')
  const [suite, setSuite] = useState('All suites')
  const [error, setError] = useState('')
  const refresh = async () => setItems(await api.benchmarks())
  const executing = active?.kind === 'Benchmark'
  useEffect(() => { void refresh().catch(error => setError(String(error))) }, [executing])
  const visible = items.filter(item => suite === 'All suites' || item.suite === suite)
  const a = items.find(item => item.id === left)
  const b = items.find(item => item.id === right)
  const warning = a && b ? comparisonIssue(a, b) : null
  return <>
    <section className="panel padded">
      <div className="section-title"><h2>Benchmark session</h2>
        {executing ? <Button size="sm" variant="outline" disabled={pending || active?.outcome === 'Stopping'} onClick={onStop}>Cancel benchmark</Button>
          : <Button size="sm" disabled={pending || launchIssue || Boolean(active) || !runtime?.benchmark} onClick={() => onLaunch('Benchmark')}>Run benchmark</Button>}
      </div>
      {executing ? <>
        <p className="panel-note">{active?.progress?.phase ?? 'Starting benchmark'}</p>
        <progress className="task-progress" aria-label="Benchmark progress" max={active?.progress?.total} value={active?.progress?.completed} />
      </> : <p className="panel-note">{runtime?.benchmark ? 'Uses the selected runtime’s reviewed benchmark entry point.' : 'Benchmark execution needs an audited recipe for the selected runtime.'}</p>}
    </section>
    <section className="panel padded">
      <div className="section-title"><h2>Saved benchmarks</h2>
        <div className="actions"><Select aria-label="Benchmark suite" value={suite} onChange={event => {
          setSuite(event.target.value); setLeft(''); setRight('')
        }}>
          {['All suites', 'Victory', 'CNF'].map(name => <option key={name}>{name}</option>)}
        </Select><Button size="sm" variant="outline" disabled={pending} onClick={() => void run(refresh)}><RefreshCw /> Refresh</Button></div>
      </div>
      {error && <Notice error>{error}</Notice>}
      {visible.length > 0 && <div className="compare-fields">{([[left, setLeft], [right, setRight]] as const).map(([value, set], index) =>
        <label key={index}><span>Run {index + 1}</span><Select value={value} onChange={event => set(event.target.value)}>
          <option value="">Choose run</option>{visible.map(item => <option value={item.id} key={item.id}>{item.id}</option>)}
        </Select></label>
      )}</div>}
      {warning && <Notice>{warning}</Notice>}
      {a && b && !warning && <BenchmarkChart a={a} b={b} />}
      {visible.map(item => <div className="flat-row" key={item.id}>
        <div><strong>{item.variant || item.id}</strong><p>{[item.suite, item.id, item.backend, item.pacing, item.source].filter(Boolean).join(' · ')}</p></div>
        <div className="text-right"><strong>{metric(item.fps, 'FPS')}</strong><p>{item.valid ? `1% low ${metric(item.onePercentLow)}` : 'Partial or invalid run'}</p></div>
      </div>)}
      {!visible.length && <Empty title="No saved benchmark results" />}
    </section>
  </>
}

function BenchmarkChart({ a, b }: { a: Benchmark; b: Benchmark }) {
  const metrics = [['Average', a.fps, b.fps], ['1% low', a.onePercentLow, b.onePercentLow],
    ['0.1% low', a.tenthPercentLow, b.tenthPercentLow]] as const
  const ceiling = Math.ceil(Math.max(a.fps ?? 0, b.fps ?? 0, a.onePercentLow ?? 0, b.onePercentLow ?? 0,
    a.tenthPercentLow ?? 0, b.tenthPercentLow ?? 0, 10) / 10) * 10
  return <figure className="comparison-chart">
    <figcaption>{a.workload} · {a.window?.toFixed(0)} s · FPS</figcaption>
    <div className="comparison-key"><span>{a.variant}</span><span>{b.variant}</span></div>
    {metrics.map(([label, first, second]) => first != null || second != null ? <div className="comparison-group" key={label}>
      <strong>{label}</strong>
      {[first, second].map((value, i) => <div key={i} className="comparison-track">
        <i style={{ width: `${(value ?? 0) * 100 / ceiling}%` }} /><span>{metric(value)}</span>
      </div>)}
    </div> : null)}
    <div className="plot-times"><span>0</span><span>{ceiling / 2}</span><span>{ceiling}</span></div>
    {(a.hitches != null || b.hitches != null) && <p className="panel-note">Hitches ≥50 ms · {a.hitches ?? '—'} / {b.hitches ?? '—'}</p>}
  </figure>
}

function Recordings({ pending, run, active, launchIssue, capture, recordable, runtime, onLaunch }: {
  pending: boolean; run: Run; active: Session | null; launchIssue: boolean; capture: boolean
  recordable: boolean; runtime?: Runtime; onLaunch: (kind: Kind) => void
}) {
  const [showArchived, setShowArchived] = useState(false)
  const cnf = runtime?.family === 'Cnf' || runtime?.family === 'Mock'
  const hotkey = runtime?.recordingHotkey ?? 'F9'
  const [items, setItems] = useState<Artifact[]>([])
  const [error, setError] = useState('')
  const refresh = async () => setItems(await api.artifacts())
  useEffect(() => { void refresh().catch(error => setError(String(error))) }, [])
  return <>
    <section className="panel padded">
      <div className="section-title"><h2><Radio size={18} /> Recording controls</h2></div>
      {recordable && <div className="flat-row"><div><strong>{cnf ? 'CNF' : 'VIctory'} input recording</strong><p>Play using a separate save snapshot. Press {hotkey} during the session to start or stop recording.</p></div>
        <Button size="sm" variant="outline" disabled={pending || launchIssue || Boolean(active)} onClick={() => onLaunch('Record')}><CircleDot /> Start recording session</Button>
      </div>}
      {capture && <div className="flat-row"><div><strong>RADV GPU capture</strong><p>Start a dedicated capture session with the audited SQTT driver. Captures add overhead.</p></div>
        {active?.kind === 'Capture' ? <Button size="sm" disabled={pending || active.outcome !== 'Running'} onClick={() => void run(api.capture, 'Capture requested')}><Camera /> Trigger capture</Button> :
          <Button size="sm" variant="outline" disabled={pending || launchIssue || Boolean(active)} onClick={() => onLaunch('Capture')}><Camera /> Start capture session</Button>}
      </div>}
      {!recordable && !capture && <Empty title="Recording controls unavailable for these graphics settings and build" />}
    </section>
    {runtime && <section className="panel padded">
      <div className="section-title"><h2>In-game controls</h2><span>{runtime.name}</span></div>
      {cnf ? <>
        <div className="flat-row"><strong>Graphics and runtime settings</strong><kbd>F10</kbd></div>
        <div className="flat-row"><div><strong>Performance overlay</strong><p>{hotkey === 'F9' ? 'During a recording session, F9 starts or stops recording instead.' : 'Available while recording.'}</p></div><kbd>F9</kbd></div>
        {hotkey !== 'F9' && <div className="flat-row"><strong>Input recording</strong><kbd>{hotkey}</kbd></div>}
      </> : <div className="flat-row"><div><strong>Input recording</strong><p>Wait for REC:ARMED, then toggle recording.</p></div><kbd>{hotkey}</kbd></div>}
    </section>}
    <section className="panel padded">
      <div className="section-title"><h2>Recorded files</h2>
        <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(refresh)}><RefreshCw /> Refresh</Button>
      </div>
      {error && <Notice error>{error}</Notice>}
      <label className="check"><input type="checkbox" checked={showArchived} onChange={event => setShowArchived(event.target.checked)} /> Show archived recordings</label>
      {items.filter(item => showArchived || !item.archived).map(item => <div className="flat-row" key={item.id}>
        <div><strong>{item.name}</strong><p>{item.kind} · {formatDate(item.modified)} · {formatBytes(item.bytes)}{item.archived && ' · Archived'}</p></div>
        <Button size="sm" variant="ghost" disabled={pending} onClick={() => void run(async () => {
          await api.archiveRecording(item.id, !item.archived)
          await refresh()
        })}>{item.archived ? 'Unarchive' : 'Archive'}</Button>
      </div>)}
      {!items.some(item => showArchived || !item.archived) && <Empty title="No input recordings or GPU captures here" />}
    </section>
  </>
}
