import { Activity, Camera, CircleDot, Copy, Download, FileText, Radio, RefreshCw, Square, Terminal, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { api, type Artifact, type Benchmark, type CnfSnapshot, type CnfSource, type Kind, type Metrics, type Runtime, type RuntimeMemory, type SessionTrace, type Settings, type Status, type Session } from '@/lib/api'
import { Button } from './ui/button'
import { duration, Empty, formatBytes, formatDate, Header, metric, Notice, Select, SessionLogDialog, type Run } from './shared'

const tabs = ['Live', 'Sessions', 'Benchmarks', 'Recordings'] as const
type Tab = typeof tabs[number]

export function DiagnosticsPage({ status, runtime, settings, pending, launchIssue, onLaunch, onStop, onImported, run, devTools }: {
  status: Status; runtime?: Runtime; settings?: Settings; pending: boolean
  launchIssue: boolean; onLaunch: (kind: Kind) => void; onStop: () => void; run: Run
  onImported: (history: Session[]) => void; devTools: boolean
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
      {(devTools ? tabs : tabs.filter(name => name !== 'Benchmarks')).map(name => <button key={name} type="button" aria-pressed={tab === name} onClick={() => setTab(name)}>{name}</button>)}
    </div>
    {tab === 'Live' && <>
      {!active && <CnfSidecarPanel pending={pending} onImported={onImported} run={run} />}
      <section className="panel padded telemetry">
        <div className="section-title"><h2><Activity size={18} /> Session telemetry</h2>{active?.synthetic && <span className="attention">Synthetic</span>}</div>
        <div className="metrics-grid">
          {[
            [metrics?.periodicFps ? 'Real FPS · runtime report' : 'Real FPS', metric(metrics?.realFps)],
            ['Measured generated FPS', metric(metrics?.generatedFps)],
            ['1% low', metric(metrics?.frameStats?.lowOne, 'FPS')],
            ['0.1% low', metric(metrics?.frameStats?.lowTenth, 'FPS')],
            ['Session hitches ≥50 ms', metrics?.totalHitches ?? '—'],
            ['Frame time', metric(metrics?.frameMs, 'ms')],
            ['Scope RAM', formatBytes(metrics?.ramBytes)],
            ['Available RAM', formatBytes(metrics?.hostAvailable)],
            ['Host PSI full · 10s', metrics?.hostPsiFull == null ? '—' : `${metrics.hostPsiFull.toFixed(2)}%`],
            ['Device VRAM', formatBytes(metrics?.vramBytes)],
            ['Device GTT', formatBytes(metrics?.gttBytes)],
            ['Peak scope RAM', formatBytes(metrics?.peaks.ramBytes)],
            ['Peak VRAM · sampled', formatBytes(metrics?.peaks.vramBytes)],
            ['Peak GTT · sampled', formatBytes(metrics?.peaks.gttBytes)],
          ].map(([label, value]) => <div key={label}><span>{label}</span><strong>{value}</strong></div>)}
        </div>
        {metrics?.pressure && <Notice error>{metrics.pressure}</Notice>}
        <div className="telemetry-charts">
          <MetricChart title="Frame time" points={points.map(point => point.frameMs)} unit="ms" value={metric(metrics?.frameMs, 'ms')} />
          <MetricChart title="VRAM" points={points.map(point => point.vramBytes)} total={metrics?.vramTotal} unit="GiB"
            value={formatBytes(metrics?.vramBytes)} />
          <MetricChart title="GTT" points={points.map(point => point.gttBytes)} total={metrics?.gttTotal} unit="GiB"
            value={formatBytes(metrics?.gttBytes)} />
          <MetricChart title="CPU preparation" points={points.map(point => point.cpuPrepMs)} unit="ms" value={metric(metrics?.cpuPrepMs, 'ms')} />
          <MetricChart title="Host memory PSI · full" points={points.map(point => point.hostPsiFull)} unit="%" value={metric(metrics?.hostPsiFull, '%')} />
          <MetricChart title="Host swap · in + out" points={points.map(point => swapPages(point.hostSwapInPages, point.hostSwapOutPages))}
            unit="pages" value={metric(swapPages(metrics?.hostSwapInPages, metrics?.hostSwapOutPages), 'pages')} />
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
        {metrics?.runtimeMemory && <RuntimeMemoryDetails memory={metrics.runtimeMemory} />}
        <p className="panel-note">Lows use the last 2,048 real-frame intervals. Hitch totals count observed real frames. VRAM and GTT are device-wide.</p>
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
    {tab === 'Benchmarks' && devTools && <Benchmarks pending={pending} run={run} runtime={runtime} active={active} launchIssue={launchIssue} onLaunch={onLaunch} onStop={onStop} />}
    {tab === 'Recordings' && <Recordings pending={pending} run={run} active={active} launchIssue={launchIssue}
      capture={Boolean(runtime?.capture)} recordable={recordable} runtime={runtime} onLaunch={onLaunch} />}
  </>
}

function swapPages(incoming?: number | null, outgoing?: number | null) {
  return incoming == null || outgoing == null ? null : incoming + outgoing
}

function timelineTime(ms: number) {
  const seconds = Math.floor(ms / 1000)
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
}

function MetricChart({ title, points, total, value, unit, timeline }: {
  title: string; points: (number | null)[]; total?: number | null; value: string; unit: 'ms' | 'GiB' | '%' | 'pages'
  timeline?: { times: number[]; start: number; end: number; marker?: number }
}) {
  const values = points.filter((sample): sample is number => sample != null)
  const scale = unit === 'GiB' ? 1024 ** 3 : 1
  const headroom = Math.max(total ?? 0, ...values, scale)
  const step = unit === 'ms' ? 10 : scale
  const ceiling = Math.ceil(headroom / step) * step
  const axis = (value: number) => Number((value / scale).toFixed(1))
  let previousMissing = true
  const trace = points.map((point, index) => {
    if (point == null) { previousMissing = true; return '' }
    const start = previousMissing
    previousMissing = false
    const x = timeline ? (timeline.times[index] - timeline.start) * 240 / (timeline.end - timeline.start)
      : 240 - (points.length - 1 - index) * 240 / 39
    return `${start ? 'M' : 'L'} ${x} ${60 - Math.min(point / ceiling, 1) * 58}`
  }).join(' ')
  const markerX = timeline?.marker == null ? null : (timeline.marker - timeline.start) * 240 / (timeline.end - timeline.start)
  const times = timeline
    ? [timeline.start, (timeline.start + timeline.end) / 2, timeline.end].map(timelineTime)
    : ['−30 s', '−15 s', 'Now']
  return <section className="metric-chart" aria-label={`${title} history`}>
    <div><strong>{title}</strong><span>{total ? `${value} / ${formatBytes(total)}` : value}</span></div>
    <div className="plot-area">
      <div className="plot-axis"><span>{axis(ceiling)} {unit}</span><span>{axis(ceiling / 2)}</span><span>0</span></div>
      <div className="plot-body">
        <svg viewBox="0 0 240 60" preserveAspectRatio="none" role="img" aria-label={`${title}, ${times[0]} to ${times[2]}. ${value}`}>
          <path className="plot-grid" d="M0 1H240 M0 30H240 M0 59H240 M120 0V60" />
          <path className="plot-line" d={trace} />
          {markerX != null && <line className="plot-marker" x1={markerX} x2={markerX} y1="0" y2="60" />}
        </svg>
        <div className="plot-times">{times.map((label, index) => <span key={index}>{label}</span>)}</div>
      </div>
    </div>
  </section>
}

function RuntimeMemoryDetails({ memory, title = 'CNF texture and descriptor memory' }: { memory: RuntimeMemory; title?: string }) {
  const mib = (value: number | null) => value == null ? '—' : `${value.toLocaleString()} MiB`
  return <details className="build-details">
    <summary>{title}{memory.atMs != null && ` · ${timelineTime(memory.atMs)}`}</summary>
    <div className="metrics-grid">
      {[
        ['Texture heap mapped', mib(memory.heapMib)],
        ['Texture heap used', mib(memory.heapTakenMib)],
        ['Retained mip memory', mib(memory.retainedMipMib)],
        ['View shapes', memory.viewsShapes?.toLocaleString()],
        ['View index entries', memory.viewsIndex?.toLocaleString()],
        ['Ownerless views', memory.viewsOwnerless?.toLocaleString()],
        ['Free view slots', memory.viewsFree?.toLocaleString()],
        ...([
          ['Mip cache hits', memory.mipsHit],
          ['Mip cache misses', memory.mipsMiss],
          ['Mip drops', memory.mipsDrop],
          ['MiB dropped', memory.mipsDropMib],
          ['MiB loaded', memory.mipsLoadMib],
          ['Mip quarantine count', memory.mipsQuarantine],
        ] as const).filter(([, value]) => value != null).map(([label, value]) => [label, value?.toLocaleString()]),
      ].map(([label, value]) => <div key={label}><span>{label}</span><strong>{value ?? '—'}</strong></div>)}
    </div>
  </details>
}

function SessionTimeline({ metrics, trace, liveSidecar = false }: { metrics: Metrics; trace: SessionTrace; liveSidecar?: boolean }) {
  const [picked, setPicked] = useState('')
  const hitch = picked === '' ? undefined : trace.hitches[Number(picked)]
  const samples = trace.samples
  const start = hitch ? Math.max(0, hitch.atMs - 15_000) : samples[0]?.atMs ?? 0
  const end = hitch ? hitch.atMs + 15_000 : Math.max(start + 5_000, samples.at(-1)?.atMs ?? 0)
  const visible = samples.filter(sample => sample.atMs >= start && sample.atMs <= end)
  const closest = hitch ? visible.reduce<(typeof visible)[number] | undefined>((best, sample) =>
    !best || Math.abs(sample.atMs - hitch.atMs) < Math.abs(best.atMs - hitch.atMs) ? sample : best, undefined)
    : visible.at(-1)
  const nearby = closest && (!hitch || Math.abs(closest.atMs - hitch.atMs) <= 5_000) ? closest : undefined
  const timeline = { times: visible.map(sample => sample.atMs), start, end, marker: hitch?.atMs }
  const peaks = metrics.peaks
  const totals = metrics.sidecar
  const memory = nearby?.runtimeMemory ?? (!hitch ? metrics.runtimeMemory : null)
  return <div className="session-timeline">
    <div className="section-title"><h2>Session timeline</h2>
      {trace.hitches.length > 0 && <Select aria-label="Inspect a stutter" value={picked} onChange={event => setPicked(event.target.value)}>
        <option value="">Entire recorded window</option>
        {trace.hitches.map((event, index) => <option key={index} value={index}>
          {timelineTime(event.atMs)}.{String(event.atMs % 1000).padStart(3, '0')} · {metric(event.frameUs / 1000, 'ms')}
        </option>)}
      </Select>}
    </div>
    <p className="panel-note">
      {hitch ? nearby ? `Nearest sample at ${timelineTime(nearby.atMs)} (${(Math.abs(nearby.atMs - hitch.atMs) / 1000).toFixed(1)} s from the hitch).` : 'No resource sample within five seconds of this hitch.'
        : trace.hitches.length ? 'Select an observed hitch to inspect the surrounding 30 seconds.' : liveSidecar || totals ? 'Sidecar summaries report hitch totals. Launcher sessions with per-frame timing can also show individual hitch timestamps.' : 'No individual hitches were recorded.'}
    </p>
    <div className="metrics-grid">
      {[
        ['Peak scope RAM', formatBytes(peaks.ramBytes)], ['Peak VRAM · sampled', formatBytes(peaks.vramBytes)],
        ['Peak GTT · sampled', formatBytes(peaks.gttBytes)], ['Available host RAM', formatBytes(nearby?.hostAvailable)],
        ['Real FPS at sample', metric(nearby?.realFps)], ['Measured generated FPS', metric(nearby?.generatedFps)],
        ['Swap in / out since prior sample', swapPages(nearby?.swapInPages, nearby?.swapOutPages) == null ? '—' : `${nearby?.swapInPages} / ${nearby?.swapOutPages} pages`],
        ['Host PSI some · 10s', metric(nearby?.hostPsiSome, '%')],
        ...(nearby?.pssBytes == null ? [] : [['Process PSS', formatBytes(nearby.pssBytes)]]),
        ...(nearby?.privateDirtyBytes == null ? [] : [['Process private dirty', formatBytes(nearby.privateDirtyBytes)]]),
        ...(nearby?.scopeAnonBytes == null ? [] : [['Scope anonymous', formatBytes(nearby.scopeAnonBytes)]]),
        ...(nearby?.scopeFileBytes == null ? [] : [['Scope file-backed', formatBytes(nearby.scopeFileBytes)]]),
      ].map(([label, value]) => <div key={label}><span>{label}</span><strong>{value}</strong></div>)}
    </div>
    <div className="telemetry-charts">
      <MetricChart title="Frame time" points={visible.map(p => p.frameMs)} unit="ms" timeline={timeline} value={metric(nearby?.frameMs, 'ms')} />
      <MetricChart title="CPU preparation" points={visible.map(p => p.cpuPrepMs)} unit="ms" timeline={timeline} value={metric(nearby?.cpuPrepMs, 'ms')} />
      <MetricChart title="Scope RAM" points={visible.map(p => p.ramBytes)} unit="GiB" timeline={timeline} value={formatBytes(nearby?.ramBytes)} />
      <MetricChart title="VRAM" points={visible.map(p => p.vramBytes)} unit="GiB" timeline={timeline} value={formatBytes(nearby?.vramBytes)} />
      <MetricChart title="GTT" points={visible.map(p => p.gttBytes)} unit="GiB" timeline={timeline} value={formatBytes(nearby?.gttBytes)} />
      <MetricChart title="Host memory PSI · full" points={visible.map(p => p.hostPsiFull)} unit="%" timeline={timeline} value={metric(nearby?.hostPsiFull, '%')} />
      <MetricChart title="Host swap · in + out" points={visible.map(p => swapPages(p.swapInPages, p.swapOutPages))} unit="pages"
        timeline={timeline} value={metric(swapPages(nearby?.swapInPages, nearby?.swapOutPages), 'pages')} />
    </div>
    {totals && <details className="build-details">
      <summary>CNF sidecar report</summary>
      <div className="metrics-grid">
        {[
          [metrics.periodicFps ? 'Median real FPS · meter' : 'Real FPS · frame intervals', metric(metrics.realFps)],
          ['1% low', metric(metrics.frameStats.lowOne, 'FPS')], ['0.1% low', metric(metrics.frameStats.lowTenth, 'FPS')],
          ['Hitches ≥50 ms', metrics.totalHitches ?? '—'],
          ['Hitches ≥100 ms', totals.hitches100Ms ?? '—'],
          ...(['p50Ms', 'p95Ms', 'p99Ms', 'p999Ms'] as const).map((key, index) =>
            [(['P50', 'P95', 'P99', 'P99.9'] as const)[index] + ' frame time', metric(totals[key], 'ms')]),
          ['Minimum meter FPS', metric(totals.minMeterFps)],
          ['Peak CPU preparation', metric(totals.maxPrepMs, 'ms')], ['Peak reported GPU wait', metric(totals.maxGpuMs, 'ms')],
          ['Minimum available RAM', formatBytes(totals.minAvailableBytes)],
          ['Total swap in / out', swapPages(totals.swapInPages, totals.swapOutPages) == null ? '—' : `${totals.swapInPages} / ${totals.swapOutPages} pages`],
        ].map(([label, value]) => <div key={label}><span>{label}</span><strong>{value}</strong></div>)}
      </div>
    </details>}
    {memory && <RuntimeMemoryDetails memory={memory} />}
    {totals?.peakRuntimeMemory && <RuntimeMemoryDetails memory={totals.peakRuntimeMemory} title="Peak texture and descriptor counters" />}
  </div>
}

function CnfSidecarPanel({ pending, onImported, run }: {pending: boolean; onImported: (history: Session[]) => void; run: Run}) {
  const [sources, setSources] = useState<CnfSource[] | null>(null)
  const [id, setId] = useState('')
  const [snapshot, setSnapshot] = useState<CnfSnapshot>()
  const [problem, setProblem] = useState('')
  const complete = snapshot?.complete ?? false
  useEffect(() => {
    if (!id || complete) return
    let active = true
    let loading = false
    const poll = async () => {
      if (loading || document.visibilityState !== 'visible') return
      loading = true
      try {
        const next = await api.cnfSnapshot(id)
        if (active) { setSnapshot(next); setProblem('') }
      } catch (error) {
        if (active) setProblem(String(error))
      } finally {
        loading = false
      }
    }
    void poll()
    const timer = window.setInterval(poll, 5000)
    return () => { active = false; window.clearInterval(timer) }
  }, [id, complete])
  return <section className="panel padded">
    <div className="section-title"><h2><Radio size={18} /> Standalone CNF telemetry</h2>
      <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(async () => setSources(await api.cnfSources()))}>
        <RefreshCw /> {sources === null ? 'Find sidecar sessions' : 'Refresh'}
      </Button>
    </div>
    {sources?.length === 0 && <p className="panel-note">No v1.1.8-stream sidecar files found.</p>}
    {!!sources?.length && <div className="flat-row">
      <Select aria-label="CNF sidecar session" value={id} onChange={event => {
        setSnapshot(undefined); setProblem(''); setId(event.target.value)
      }}>
        <option value="">Choose a session</option>
        {sources.map(source => <option key={source.id} value={source.id}>{source.mode} · {source.id.slice(-15)}{source.completed ? ' · Report available' : ''}</option>)}
      </Select>
      {snapshot?.complete && <Button size="sm" variant="outline" disabled={pending || !snapshot.trace.samples.length}
        onClick={() => void run(async () => onImported(await api.importCnf(id)), 'CNF sidecar saved to session history')}>Add to history</Button>}
    </div>}
    {problem && <Notice error>{problem}</Notice>}
    {snapshot && <>
      <p className="panel-note">{snapshot.complete ? 'Completed sidecar report' : 'Live CSV preview · refreshes every five seconds'}</p>
      <SessionTimeline key={id} metrics={snapshot.metrics} trace={snapshot.trace} liveSidecar={!snapshot.complete} />
    </>}
  </section>
}

type Direction = 'higher' | 'lower'
type CompareRow = { label: string; a: number | null | undefined; b: number | null | undefined; better: Direction; format: (value: number) => string }

const fps = (value: number) => `${value.toFixed(1)} FPS`
const ms = (value: number) => `${value.toFixed(1)} ms`
const count = (value: number) => value.toFixed(0)

function compareRows(a: Session, b: Session): CompareRow[] {
  const hitches = (session: Session) => session.metrics.totalHitches ?? session.metrics.frameStats.hitches
  return [
    { label: 'Real FPS', a: a.metrics.realFps, b: b.metrics.realFps, better: 'higher', format: fps },
    { label: 'Frame time', a: a.metrics.frameMs, b: b.metrics.frameMs, better: 'lower', format: ms },
    { label: '1% low', a: a.metrics.frameStats.lowOne, b: b.metrics.frameStats.lowOne, better: 'higher', format: fps },
    { label: '0.1% low', a: a.metrics.frameStats.lowTenth, b: b.metrics.frameStats.lowTenth, better: 'higher', format: fps },
    { label: 'Hitches ≥ 50 ms', a: hitches(a), b: hitches(b), better: 'lower', format: count },
    { label: 'CPU preparation', a: a.metrics.cpuPrepMs, b: b.metrics.cpuPrepMs, better: 'lower', format: ms },
    { label: 'Peak RAM', a: a.metrics.peaks.ramBytes, b: b.metrics.peaks.ramBytes, better: 'lower', format: formatBytes },
    { label: 'Peak VRAM', a: a.metrics.peaks.vramBytes, b: b.metrics.peaks.vramBytes, better: 'lower', format: formatBytes },
    { label: 'Peak GTT', a: a.metrics.peaks.gttBytes, b: b.metrics.peaks.gttBytes, better: 'lower', format: formatBytes },
  ]
}

function comparisonCaveats(a: Session, b: Session) {
  const notes: string[] = []
  if (a.runtimeId !== b.runtimeId || a.revision !== b.revision) notes.push('Different runtime builds')
  if (a.kind !== b.kind) notes.push('Different session types')
  if (a.synthetic !== b.synthetic) notes.push('One session is synthetic')
  if (Boolean(a.performanceProfile) !== Boolean(b.performanceProfile)) notes.push('Only one session used the performance power profile')
  if ([a, b].some(session => session.outcome === 'Failed')) notes.push('A failed session can end before its numbers settle')
  if ([a, b].some(session => session.seconds < 120)) notes.push('Sessions shorter than two minutes are noisy')
  return notes
}

/** "+3 (+18%)". Values that round to zero carry no sign. */
function signedChange(row: CompareRow, delta: number, share: number | null) {
  const amount = row.format(Math.abs(delta))
  const zero = !/[1-9]/.test(amount)
  const value = `${zero ? '' : delta > 0 ? '+' : '−'}${amount}`
  if (share == null || !Number.isFinite(share)) return value
  const percent = Math.round(Math.abs(share) * 100)
  return `${value} (${percent === 0 ? '' : share > 0 ? '+' : '−'}${percent}%)`
}

function SessionComparison({ a, b }: { a: Session; b: Session }) {
  const rows = compareRows(a, b).filter(row => row.a != null || row.b != null)
  const caveats = comparisonCaveats(a, b)
  const label = (session: Session) => `${formatDate(session.started)} · ${duration(session.seconds)}`
  return <div className="session-compare">
    <table>
      <thead><tr><th scope="col">Compared</th><th scope="col">A <small>{label(a)}</small></th><th scope="col">B <small>{label(b)}</small></th><th scope="col">Change</th></tr></thead>
      <tbody>
        <tr><th scope="row">Runtime</th><td>{a.runtime}</td><td>{b.runtime}</td><td>{a.runtimeId === b.runtimeId && a.revision === b.revision ? 'Same' : 'Differs'}</td></tr>
        <tr><th scope="row">Graphics</th><td>{a.graphicsMode}</td><td>{b.graphicsMode}</td><td>{a.graphicsMode === b.graphicsMode ? 'Same' : 'Differs'}</td></tr>
        {rows.map(row => {
          const delta = row.a != null && row.b != null ? row.b - row.a : null
          const share = delta != null && row.a ? delta / Math.abs(row.a) : null
          const tone = delta == null || Math.abs(share ?? 0) < 0.02 ? '' : (delta > 0) === (row.better === 'higher') ? 'better' : 'worse'
          return <tr key={row.label}><th scope="row">{row.label}</th>
            <td>{row.a == null ? '—' : row.format(row.a)}</td>
            <td>{row.b == null ? '—' : row.format(row.b)}</td>
            <td className={tone}>{delta == null ? '—' : signedChange(row, delta, share)}</td>
          </tr>
        })}
      </tbody>
    </table>
    <p className="panel-note">{[...caveats, 'Gameplay conditions vary between sessions'].join(' · ')}</p>
  </div>
}

function Sessions({ history, pending, run }: { history: Session[]; pending: boolean; run: Run }) {
  const [comparison, setComparison] = useState<string[]>([])
  const [exported, setExported] = useState('')
  const [timeline, setTimeline] = useState<{id: string; trace: SessionTrace}>()
  const [log, setLog] = useState<Session | null>(null)
  const [preview, setPreview] = useState<{ session: Session; text: string } | null>(null)
  const [copied, setCopied] = useState(false)
  const previewRef = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = previewRef.current
    if (preview && dialog && !dialog.open) dialog.showModal()
  }, [preview])
  const selected = history.filter(session => comparison.includes(session.id)).sort((x, y) => x.started - y.started)
  return <section className="panel padded">
    <div className="section-title"><h2><FileText size={18} /> Session history</h2><span>Select two sessions to compare</span></div>
    {selected.length === 2 && <SessionComparison a={selected[0]} b={selected[1]} />}
    {exported && <Notice>Report saved to {exported}</Notice>}
    {history.map(session => <div key={session.id} className="session-history-entry"><div className="flat-row session-row">
      <label className="check"><input type="checkbox" aria-label={`Compare ${session.runtime} ${formatDate(session.started)}`}
        checked={comparison.includes(session.id)} onChange={event => setComparison(prev => event.target.checked
          ? [...prev.slice(-1), session.id] : prev.filter(id => id !== session.id))} /></label>
      <div className="flex-1"><strong>{session.runtime}</strong><p>{formatDate(session.started)} · {duration(session.seconds)} · {session.kind === 'DiagnosticPlay' ? 'Diagnostic Play' : session.kind} · {session.graphicsMode}</p></div>
      <div><strong className={session.outcome === 'Failed' ? 'text-danger' : ''}>{session.outcome}</strong>
        <p>{session.explanation ?? (session.outcome === 'Failed' ? `Exit ${session.exitCode ?? 'signal'}` : metric(session.metrics.realFps, 'FPS'))}</p>
      </div>
      {session.hasLog && <Button size="sm" variant="outline" onClick={() => setLog(session)}><Terminal /> Log</Button>}
      {session.hasTrace && <Button size="sm" variant="outline" aria-expanded={timeline?.id === session.id} disabled={pending}
        onClick={() => {
          if (timeline?.id === session.id) { setTimeline(undefined); return }
          void run(async () => {
            const trace = await api.trace(session.id)
            if (trace) setTimeline({id: session.id, trace})
          })
        }}><Activity /> Timeline</Button>}
      <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(async () => {
        const report = await api.diagnosticPreview(session.id)
        setPreview({ session, text: JSON.stringify(report, null, 2) })
      })}><Download /> Export report</Button>
    </div>{timeline?.id === session.id && <SessionTimeline key={session.id} metrics={session.metrics} trace={timeline.trace} />}</div>)}
    {!history.length && <Empty title="No completed sessions" />}
    {log && <SessionLogDialog session={log} onClose={() => setLog(null)} />}
    {preview && <dialog ref={previewRef} className="confirm-dialog log-dialog" aria-label="Diagnostic report preview" onClose={() => setPreview(null)}>
      <div className="section-title"><h2>Report preview</h2>
        <Button variant="ghost" size="icon" aria-label="Close preview" onClick={() => previewRef.current?.close()}><X /></Button>
      </div>
      <p className="panel-note">Your home folder, configured runtime roots, username, hostname and user ID are redacted. Absolute paths outside those roots are not changed, so review them before sharing. Logs, environment variables and save contents are never included.</p>
      <pre tabIndex={0}>{preview.text}</pre>
      <p className="panel-note flow">The report is saved as <code>reports/session-{preview.session.id}.json</code> in VI Launcher's data directory. Copy it here to attach it to an issue.</p>
      <div className="actions">
        <Button variant="outline" onClick={() => {
          if (!navigator.clipboard) { setCopied(false); return }
          void navigator.clipboard.writeText(preview.text).then(() => setCopied(true)).catch(() => setCopied(false))
        }}><Copy /> {copied ? 'Copied' : 'Copy report'}</Button>
        <Button variant="outline" onClick={() => previewRef.current?.close()}>Cancel</Button>
        <Button disabled={pending} onClick={() => void run(async () => {
          const path = await api.export(preview.session.id)
          setExported(path)
          setPreview(null)
        }, 'Report exported')}>Save report</Button>
      </div>
    </dialog>}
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
