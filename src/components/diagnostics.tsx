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
  const logs = status.logs.filter(line => line.toLowerCase().includes(filter.toLowerCase()))
  useEffect(() => { latestMetrics.current = metrics }, [metrics])
  useEffect(() => {
    setPoints([])
    if (!active?.id) return
    const handle = window.setInterval(() => {
      const sample = latestMetrics.current
      if (sample) setPoints(prev => [...prev.slice(-39), sample])
    }, 750)
    return () => window.clearInterval(handle)
  }, [active?.id])
  useEffect(() => {
    if (follow && logsRef.current) logsRef.current.scrollTop = logsRef.current.scrollHeight
  }, [status.logs, follow, tab])
  const recordable = Boolean(settings && runtime?.recordingModes.includes(settings.mode) &&
    runtime.recordingUnsupportedOptions.every(id => {
      const current = settings.options[id]
      return current === undefined || current === runtime.options.find(option => option.id === id)?.default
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
            ['Frame time', metric(metrics?.frameMs, 'ms')],
            ['Scope RAM', formatBytes(metrics?.ramBytes)],
            ['Device VRAM', formatBytes(metrics?.vramBytes)],
            ['Device GTT', formatBytes(metrics?.gttBytes)],
          ].map(([label, value]) => <div key={label}><span>{label}</span><strong>{value}</strong></div>)}
        </div>
        {metrics?.pressure && <Notice error>{metrics.pressure}</Notice>}
        <div className="telemetry-charts">
          <MetricChart title="Frame time" points={points.map(point => point.frameMs)} value={metric(metrics?.frameMs, 'ms')} />
          <MetricChart title="VRAM" points={points.map(point => point.vramBytes)} total={metrics?.vramTotal}
            value={formatBytes(metrics?.vramBytes)} />
          <MetricChart title="GTT" points={points.map(point => point.gttBytes)} total={metrics?.gttTotal}
            value={formatBytes(metrics?.gttBytes)} />
        </div>
        <p className="panel-note">FPS comes from timed presents. VRAM and GTT are device-wide.</p>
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
    {tab === 'Benchmarks' && <Benchmarks pending={pending} run={run} />}
    {tab === 'Recordings' && <Recordings pending={pending} run={run} active={active} launchIssue={launchIssue}
      capture={Boolean(runtime?.capture)} recordable={recordable} runtime={runtime} onLaunch={onLaunch} />}
  </>
}

function MetricChart({ title, points, total, value }: {
  title: string; points: (number | null)[]; total?: number | null; value: string
}) {
  const values = points.filter((sample): sample is number => sample != null)
  const max = Math.max(total ?? 0, ...values, 1)
  return <section className="metric-chart" aria-label={`${title} history`}>
    <div><strong>{title}</strong><span>{total ? `${value} / ${formatBytes(total)}` : value}</span></div>
    {values.length ? <div className="frame-chart" role="img" aria-label={`${title}, latest ${value}`}>
      {values.map((sample, index) => <i key={index} style={{ height: `${Math.max(3, sample / max * 100)}%` }} />)}
    </div> : <div className="metric-chart-empty">Waiting for samples</div>}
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

function Benchmarks({ pending, run }: { pending: boolean; run: Run }) {
  const [items, setItems] = useState<Benchmark[]>([])
  const [left, setLeft] = useState('')
  const [right, setRight] = useState('')
  const [error, setError] = useState('')
  const refresh = async () => setItems(await api.benchmarks())
  useEffect(() => { void refresh().catch(error => setError(String(error))) }, [])
  const a = items.find(item => item.id === left)
  const b = items.find(item => item.id === right)
  const comparable = a && b && a.id !== b.id && a.valid && b.valid && a.workload === b.workload &&
    a.backend === b.backend && a.pacing === b.pacing && a.profile === b.profile && a.source === b.source &&
    a.exeHash.length > 0 && a.exeHash === b.exeHash && a.cacheSet === b.cacheSet
  return <section className="panel padded">
    <div className="section-title"><h2>Victory Bench results</h2>
      <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(refresh)}><RefreshCw /> Refresh</Button>
    </div>
    <p className="panel-note">Imports existing result files from victory-bench. Benchmark execution is manual.</p>
    {error && <Notice error>{error}</Notice>}
    {items.length > 0 && <div className="compare-fields">{([[left, setLeft], [right, setRight]] as const).map(([value, set], index) =>
      <label key={index}><span>Run {index + 1}</span><Select value={value} onChange={event => set(event.target.value)}>
        <option value="">Choose run</option>{items.map(item => <option value={item.id} key={item.id}>{item.id}</option>)}
      </Select></label>
    )}</div>}
    {a && b && <Notice>{comparable ? `${a.variant} ${metric(a.fps, 'FPS')} · ${b.variant} ${metric(b.fps, 'FPS')} · ${a.workload}`
      : 'The selected results have different run conditions or a failed validation.'}</Notice>}
    {items.map(item => <div className="flat-row" key={item.id}>
      <div><strong>{item.variant || item.id}</strong><p>{item.id} · {item.backend} · {item.pacing}{item.source && ` · ${item.source}`}</p></div>
      <div className="text-right"><strong>{metric(item.fps, 'FPS')}</strong><p>{item.valid ? `1% low ${metric(item.onePercentLow)}` : 'Invalid run'}</p></div>
    </div>)}
    {!items.length && <Empty title="No saved benchmark results" />}
  </section>
}

function Recordings({ pending, run, active, launchIssue, capture, recordable, runtime, onLaunch }: {
  pending: boolean; run: Run; active: Session | null; launchIssue: boolean; capture: boolean
  recordable: boolean; runtime?: Runtime; onLaunch: (kind: Kind) => void
}) {
  const [showArchived, setShowArchived] = useState(false)
  const cnf = runtime?.family === 'Cnf' || runtime?.family === 'Mock'
  const [items, setItems] = useState<Artifact[]>([])
  const [error, setError] = useState('')
  const refresh = async () => setItems(await api.artifacts())
  useEffect(() => { void refresh().catch(error => setError(String(error))) }, [])
  return <>
    <section className="panel padded">
      <div className="section-title"><h2><Radio size={18} /> Recording controls</h2></div>
      {recordable && <div className="flat-row"><div><strong>{cnf ? 'CNF' : 'VIctory'} input recording</strong><p>Play using a separate save snapshot. Press F9 during the session to start or stop recording.</p></div>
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
        <div className="flat-row"><div><strong>Performance overlay</strong><p>During a recording session, F9 starts or stops recording instead.</p></div><kbd>F9</kbd></div>
      </> : <div className="flat-row"><div><strong>Input recording</strong><p>Wait for REC:ARMED. Press F9 to start, then press it again to save.</p></div><kbd>F9</kbd></div>}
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
